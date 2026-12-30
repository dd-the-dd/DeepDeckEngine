use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::{OracleCardFace, OracleCardParseRequest, parse_oracle_card};

#[path = "tests/snapshot_bindings.rs"]
mod snapshot_bindings;

#[path = "tests/bound_object_zone_identity.rs"]
mod bound_object_zone_identity;

#[path = "tests/assist_runtime.rs"]
mod assist_runtime;

#[path = "tests/bending_runtime.rs"]
mod bending_runtime;

#[path = "tests/banding_runtime.rs"]
mod banding_runtime;

#[path = "tests/cipher_runtime.rs"]
mod cipher_runtime;

#[path = "tests/landwalk_runtime.rs"]
mod landwalk_runtime;

#[path = "tests/keyword_expansion_runtime.rs"]
mod keyword_expansion_runtime;

#[path = "tests/keyword_template_definitions_runtime.rs"]
mod keyword_template_definitions_runtime;

#[path = "tests/league_regression_runtime.rs"]
mod league_regression_runtime;

#[path = "tests/control_copy_players_runtime.rs"]
mod control_copy_players_runtime;

#[path = "tests/league_permission_selection_runtime.rs"]
mod league_permission_selection_runtime;

#[path = "tests/league_reference_runtime.rs"]
mod league_reference_runtime;

#[path = "tests/linked_duration_runtime.rs"]
mod linked_duration_runtime;

#[path = "tests/antecedent_producers_runtime.rs"]
mod antecedent_producers_runtime;

#[path = "tests/action_result_domains_countables_runtime.rs"]
mod action_result_domains_countables_runtime;

#[path = "tests/antecedent_producers_batch11_runtime.rs"]
mod antecedent_producers_batch11_runtime;
#[path = "tests/card_action_copy_lowering_b22_runtime.rs"]
mod card_action_copy_lowering_b22_runtime;
#[path = "tests/card_collections_lowering_batch13_runtime.rs"]
mod card_collections_lowering_batch13_runtime;
#[path = "tests/card_zone_operands_runtime.rs"]
mod card_zone_operands_runtime;

#[path = "tests/cast_history_current_object_runtime.rs"]
mod cast_history_current_object_runtime;
#[path = "tests/castable_card_runtime.rs"]
mod castable_card_runtime;
#[path = "tests/graveyard_exile_payment_runtime.rs"]
mod graveyard_exile_payment_runtime;
#[path = "tests/mana_prohibited_cast_runtime.rs"]
mod mana_prohibited_cast_runtime;
#[path = "tests/printed_characteristics_runtime.rs"]
mod printed_characteristics_runtime;
#[path = "tests/rebound_runtime.rs"]
mod rebound_runtime;
#[path = "tests/restated_result_subject_runtime.rs"]
mod restated_result_subject_runtime;
#[path = "tests/staged_spell_targets_runtime.rs"]
mod staged_spell_targets_runtime;

#[path = "tests/object_to_zone_frame_runtime.rs"]
mod object_to_zone_frame_runtime;

#[path = "tests/derived_player_performers_runtime.rs"]
mod derived_player_performers_runtime;

#[path = "tests/zone_move_collections_runtime.rs"]
mod zone_move_collections_runtime;

#[path = "tests/effect_coordination_runtime.rs"]
mod effect_coordination_runtime;

#[path = "tests/reference_anaphora_runtime.rs"]
mod reference_anaphora_runtime;

#[path = "tests/antecedent_continuation_runtime.rs"]
mod antecedent_continuation_runtime;
#[path = "tests/binding_environment_runtime.rs"]
mod binding_environment_runtime;
#[path = "tests/condition_bound_object_predicates_b25_runtime.rs"]
mod condition_bound_object_predicates_b25_runtime;
#[path = "tests/condition_guards_runtime.rs"]
mod condition_guards_runtime;
#[path = "tests/condition_zone_of_function_runtime.rs"]
mod condition_zone_of_function_runtime;
#[path = "tests/measured_instruction_runtime.rs"]
mod measured_instruction_runtime;
#[path = "tests/zone_of_function_trigger_runtime.rs"]
mod zone_of_function_trigger_runtime;

#[path = "tests/effect_subject_runtime.rs"]
mod effect_subject_runtime;

#[path = "tests/player_slot_performer_runtime.rs"]
mod player_slot_performer_runtime;

#[path = "tests/library_search_bound_runtime.rs"]
mod library_search_bound_runtime;

#[path = "tests/source_lki_runtime.rs"]
mod source_lki_runtime;

#[path = "tests/destroy_permanent_contract.rs"]
mod destroy_permanent_contract;

#[path = "tests/token_runtime.rs"]
mod token_runtime;

#[path = "tests/suspend_keyword_runtime.rs"]
mod suspend_keyword_runtime;

#[path = "tests/regeneration_shield_runtime.rs"]
mod regeneration_shield_runtime;

#[path = "tests/restored_actions_runtime.rs"]
mod restored_actions_runtime;

#[path = "tests/attach_legality_runtime.rs"]
mod attach_legality_runtime;

#[path = "tests/enchant_aura_runtime.rs"]
mod enchant_aura_runtime;

#[path = "tests/graveyard_aura_runtime.rs"]
mod graveyard_aura_runtime;

#[path = "tests/path_to_exile.rs"]
mod path_to_exile;

#[path = "tests/zone_change_search.rs"]
mod zone_change_search;

#[path = "tests/damage_runtime.rs"]
mod damage_runtime;

#[path = "tests/kicked_damage_runtime.rs"]
mod kicked_damage_runtime;

#[path = "tests/sentence_condition_runtime.rs"]
mod sentence_condition_runtime;

#[path = "tests/program_control_outcomes_runtime.rs"]
mod program_control_outcomes_runtime;

#[path = "tests/once_each_turn_runtime.rs"]
mod once_each_turn_runtime;

#[path = "tests/reflexive_guard_runtime.rs"]
mod reflexive_guard_runtime;

#[path = "tests/program_iteration_runtime.rs"]
mod program_iteration_runtime;

#[path = "tests/local_damage_life_fsm_runtime.rs"]
mod local_damage_life_fsm_runtime;

#[path = "tests/plain_damage_fsm_runtime.rs"]
mod plain_damage_fsm_runtime;

#[path = "tests/damage_forms_runtime.rs"]
mod damage_forms_runtime;

#[path = "tests/dismember_runtime.rs"]
mod dismember_runtime;

#[path = "tests/counter_spell_fsm_runtime.rs"]
mod counter_spell_fsm_runtime;

#[path = "tests/arcane_denial_runtime.rs"]
mod arcane_denial_runtime;

#[path = "tests/effect_created_rules_runtime.rs"]
mod effect_created_rules_runtime;

#[path = "tests/card_action_bindings_delayed_lki_b29_runtime.rs"]
mod card_action_bindings_delayed_lki_b29_runtime;

#[path = "tests/created_delayed_triggers_b16_runtime.rs"]
mod created_delayed_triggers_b16_runtime;

#[path = "tests/created_rules_lifetimes_b19_runtime.rs"]
mod created_rules_lifetimes_b19_runtime;

#[path = "tests/followed_object_triggers_b20_runtime.rs"]
mod followed_object_triggers_b20_runtime;

#[path = "tests/control_loss_created_triggers_b25_runtime.rs"]
mod control_loss_created_triggers_b25_runtime;

#[path = "tests/coin_flip_streak_b20_runtime.rs"]
mod coin_flip_streak_b20_runtime;

#[path = "tests/antecedent_producers_b21_runtime.rs"]
mod antecedent_producers_b21_runtime;
#[path = "tests/antecedent_registry_b25_runtime.rs"]
mod antecedent_registry_b25_runtime;
#[path = "tests/engine_gaps_lane_b23_runtime.rs"]
mod engine_gaps_lane_b23_runtime;
#[path = "tests/engine_gaps_lane_b24_runtime.rs"]
mod engine_gaps_lane_b24_runtime;

#[path = "tests/emblems_b17_runtime.rs"]
mod emblems_b17_runtime;

#[path = "tests/replacement_vocabulary_runtime.rs"]
mod replacement_vocabulary_runtime;

#[path = "tests/counter_protection_runtime.rs"]
mod counter_protection_runtime;

#[path = "tests/riot_runtime.rs"]
mod riot_runtime;

#[path = "tests/entry_frame_runtime.rs"]
mod entry_frame_runtime;

#[path = "tests/conditional_static_runtime.rs"]
mod conditional_static_runtime;

#[path = "tests/condition_atom_language_runtime.rs"]
mod condition_atom_language_runtime;

#[path = "tests/state_condition_atoms_runtime.rs"]
mod state_condition_atoms_runtime;

#[path = "tests/cast_history_outcome_runtime.rs"]
mod cast_history_outcome_runtime;

#[path = "tests/bound_object_condition_atoms_runtime.rs"]
mod bound_object_condition_atoms_runtime;

#[path = "tests/static_characteristics_runtime.rs"]
mod static_characteristics_runtime;

#[path = "tests/static_continuous_family_runtime.rs"]
mod static_continuous_family_runtime;

#[path = "tests/animation_layers_runtime.rs"]
mod animation_layers_runtime;

#[path = "tests/characteristic_change_frame_runtime.rs"]
mod characteristic_change_frame_runtime;

#[path = "tests/mobilize_primitives_runtime.rs"]
mod mobilize_primitives_runtime;

#[path = "tests/earthbend_primitives_runtime.rs"]
mod earthbend_primitives_runtime;

#[path = "tests/empower_jace_runtime.rs"]
mod empower_jace_runtime;

#[path = "tests/keyword_actions_runtime.rs"]
mod keyword_actions_runtime;

#[path = "tests/library_top_runtime.rs"]
mod library_top_runtime;

#[path = "tests/where_x_binding_runtime.rs"]
mod where_x_binding_runtime;

#[path = "tests/earthbender_reflexive_runtime.rs"]
mod earthbender_reflexive_runtime;

#[path = "tests/saga_runtime.rs"]
mod saga_runtime;

#[path = "tests/force_of_negation_runtime.rs"]
mod force_of_negation_runtime;

#[path = "tests/cyclonic_rift_overload_runtime.rs"]
mod cyclonic_rift_overload_runtime;

#[path = "tests/mana_value_counter_fsm_runtime.rs"]
mod mana_value_counter_fsm_runtime;

#[path = "tests/counter_stack_object_runtime.rs"]
mod counter_stack_object_runtime;

#[path = "tests/counter_cost_mana_source_runtime.rs"]
mod counter_cost_mana_source_runtime;
#[path = "tests/delirium_calculated_stats_runtime.rs"]
mod delirium_calculated_stats_runtime;
#[path = "tests/free_cast_chain_runtime.rs"]
mod free_cast_chain_runtime;
#[path = "tests/offered_cast_cost_runtime.rs"]
mod offered_cast_cost_runtime;
#[path = "tests/prepare_spell_card_runtime.rs"]
mod prepare_spell_card_runtime;
#[path = "tests/requiting_hex_runtime.rs"]
mod requiting_hex_runtime;

#[path = "tests/announced_x_blight_runtime.rs"]
mod announced_x_blight_runtime;
#[path = "tests/outside_game_wish_runtime.rs"]
mod outside_game_wish_runtime;

#[path = "tests/antecedent_registry_residuals_b24_runtime.rs"]
mod antecedent_registry_residuals_b24_runtime;
#[path = "tests/card_action_observation_outcomes_b25_runtime.rs"]
mod card_action_observation_outcomes_b25_runtime;
#[path = "tests/condition_action_outcomes_b23_runtime.rs"]
mod condition_action_outcomes_b23_runtime;
#[path = "tests/shared_group_action_result_runtime.rs"]
mod shared_group_action_result_runtime;

#[path = "tests/fatal_push_runtime.rs"]
mod fatal_push_runtime;

#[path = "tests/trigger_frame_runtime.rs"]
mod trigger_frame_runtime;

#[path = "tests/player_action_event_runtime.rs"]
mod player_action_event_runtime;

#[path = "tests/event_slots_player_events_runtime.rs"]
mod event_slots_player_events_runtime;

#[path = "tests/trigger_event_language_runtime.rs"]
mod trigger_event_language_runtime;

#[path = "tests/source_damage_event_runtime.rs"]
mod source_damage_event_runtime;

#[path = "tests/counter_event_runtime.rs"]
mod counter_event_runtime;

#[path = "tests/shared_quantity_slots_runtime.rs"]
mod shared_quantity_slots_runtime;

#[path = "tests/ability_loss_then_destroy_runtime.rs"]
mod ability_loss_then_destroy_runtime;

#[path = "tests/object_state_predicate_runtime.rs"]
mod object_state_predicate_runtime;

#[path = "tests/characteristic_batch_runtime.rs"]
mod characteristic_batch_runtime;

#[path = "tests/coordinated_static_subject_runtime.rs"]
mod coordinated_static_subject_runtime;

#[path = "tests/alternative_life_payment_runtime.rs"]
mod alternative_life_payment_runtime;

#[path = "tests/static_player_permissions_runtime.rs"]
mod static_player_permissions_runtime;

#[path = "tests/cast_play_static_permissions_b19_runtime.rs"]
mod cast_play_static_permissions_b19_runtime;

#[path = "tests/zone_change_operands_destinations_b20_runtime.rs"]
mod zone_change_operands_destinations_b20_runtime;

#[path = "tests/object_domain_inference_runtime.rs"]
mod object_domain_inference_runtime;

#[path = "tests/saga_chapter_program_runtime.rs"]
mod saga_chapter_program_runtime;

#[path = "tests/aggregate_numeric_runtime.rs"]
mod aggregate_numeric_runtime;

#[path = "tests/quantified_condition_runtime.rs"]
mod quantified_condition_runtime;

#[path = "tests/numeric_aggregate_runtime.rs"]
mod numeric_aggregate_runtime;

#[path = "tests/barrowgoyf_runtime.rs"]
mod barrowgoyf_runtime;

#[path = "tests/subtype_replacement_runtime.rs"]
mod subtype_replacement_runtime;

#[path = "tests/turn_count_runtime.rs"]
mod turn_count_runtime;

#[path = "tests/conditional_casting_reduction_runtime.rs"]
mod conditional_casting_reduction_runtime;

#[path = "tests/target_conditional_casting_reduction_runtime.rs"]
mod target_conditional_casting_reduction_runtime;

#[path = "tests/spell_cost_frames_runtime.rs"]
mod spell_cost_frames_runtime;

#[path = "tests/eddymurk_crab_runtime.rs"]
mod eddymurk_crab_runtime;

#[path = "tests/tormods_crypt_runtime.rs"]
mod tormods_crypt_runtime;

#[path = "tests/sages_row_denizen_runtime.rs"]
mod sages_row_denizen_runtime;

#[path = "tests/optional_cost_outcome_runtime.rs"]
mod optional_cost_outcome_runtime;

#[path = "tests/payment_instruction_runtime.rs"]
mod payment_instruction_runtime;

#[path = "tests/optional_action_outcome_runtime.rs"]
mod optional_action_outcome_runtime;

#[path = "tests/player_performer_cells_runtime.rs"]
mod player_performer_cells_runtime;

#[path = "tests/tap_objects_cost_runtime.rs"]
mod tap_objects_cost_runtime;

#[path = "tests/payment_cost_contexts_runtime.rs"]
mod payment_cost_contexts_runtime;

#[path = "tests/cost_choices_are_no_targets_runtime.rs"]
mod cost_choices_are_no_targets_runtime;

#[path = "tests/chosen_tap_cost_runtime.rs"]
mod chosen_tap_cost_runtime;

#[path = "tests/cost_activation_frame_runtime.rs"]
mod cost_activation_frame_runtime;

#[path = "tests/unless_payment_runtime.rs"]
mod unless_payment_runtime;

#[path = "tests/permanent_attacks_event_runtime.rs"]
mod permanent_attacks_event_runtime;

#[path = "tests/combat_event_model_runtime.rs"]
mod combat_event_model_runtime;

#[path = "tests/damage_event_model_runtime.rs"]
mod damage_event_model_runtime;

#[path = "tests/zone_change_event_model_runtime.rs"]
mod zone_change_event_model_runtime;

#[path = "tests/condition_antecedents_outcomes_runtime.rs"]
mod condition_antecedents_outcomes_runtime;

#[path = "tests/event_slot_tails_runtime.rs"]
mod event_slot_tails_runtime;

#[path = "tests/event_object_slot_tails_b16_runtime.rs"]
mod event_object_slot_tails_b16_runtime;

#[path = "tests/cast_event_model_runtime.rs"]
mod cast_event_model_runtime;

#[path = "tests/exalted_runtime.rs"]
mod exalted_runtime;

#[path = "tests/parameterized_keyword_runtime.rs"]
mod parameterized_keyword_runtime;

#[path = "tests/cast_play_permissions_mana_spending_runtime.rs"]
mod cast_play_permissions_mana_spending_runtime;
#[path = "tests/condition_cast_record_pronoun_runtime.rs"]
mod condition_cast_record_pronoun_runtime;
#[path = "tests/condition_duration_runtime.rs"]
mod condition_duration_runtime;
#[path = "tests/created_entry_replacement_runtime.rs"]
mod created_entry_replacement_runtime;
#[path = "tests/event_count_runtime.rs"]
mod event_count_runtime;
#[path = "tests/graveyard_departure_history_runtime.rs"]
mod graveyard_departure_history_runtime;
#[path = "tests/graveyard_source_return_runtime.rs"]
mod graveyard_source_return_runtime;
#[path = "tests/hideaway_runtime.rs"]
mod hideaway_runtime;
#[path = "tests/keyword_designations_batch16_runtime.rs"]
mod keyword_designations_batch16_runtime;
#[path = "tests/keyword_template_batch13_runtime.rs"]
mod keyword_template_batch13_runtime;
#[path = "tests/keyword_template_batch7_runtime.rs"]
mod keyword_template_batch7_runtime;
#[path = "tests/keyword_template_crew_runtime.rs"]
mod keyword_template_crew_runtime;
#[path = "tests/keyword_template_rows_runtime.rs"]
mod keyword_template_rows_runtime;
#[path = "tests/keyword_template_runtime.rs"]
mod keyword_template_runtime;
#[path = "tests/numeric_expression_runtime.rs"]
mod numeric_expression_runtime;
#[path = "tests/object_qualifier_runtime.rs"]
mod object_qualifier_runtime;
#[path = "tests/object_query_relatives_batch19_runtime.rs"]
mod object_query_relatives_batch19_runtime;
#[path = "tests/player_quantity_replacement_runtime.rs"]
mod player_quantity_replacement_runtime;
#[path = "tests/plural_effect_subject_runtime.rs"]
mod plural_effect_subject_runtime;
#[path = "tests/runtime_smoke.rs"]
mod runtime_smoke;
#[path = "tests/target_collection_runtime.rs"]
mod target_collection_runtime;
#[path = "tests/temporary_continuous_rules_runtime.rs"]
mod temporary_continuous_rules_runtime;

#[path = "tests/land_type_setting_runtime.rs"]
mod land_type_setting_runtime;

#[path = "tests/granted_mana_conditional_statics_runtime.rs"]
mod granted_mana_conditional_statics_runtime;

#[path = "tests/shared_cost_permanents_runtime.rs"]
mod shared_cost_permanents_runtime;

#[path = "tests/static_modifier_frame_runtime.rs"]
mod static_modifier_frame_runtime;

#[path = "tests/final_board_runtime.rs"]
mod final_board_runtime;

#[path = "tests/view_keywords_runtime.rs"]
mod view_keywords_runtime;

#[path = "tests/alternative_additional_cost_runtime.rs"]
mod alternative_additional_cost_runtime;
#[path = "tests/card_zone_chosen_type_runtime.rs"]
mod card_zone_chosen_type_runtime;
#[path = "tests/casting_payment_schema_runtime.rs"]
mod casting_payment_schema_runtime;
#[path = "tests/declared_target_controllers_runtime.rs"]
mod declared_target_controllers_runtime;
#[path = "tests/target_prompts_runtime.rs"]
mod target_prompts_runtime;

#[path = "tests/activated_rule_execution.rs"]
mod activated_rule_execution;

#[path = "tests/graveyard_source_activation_runtime.rs"]
mod graveyard_source_activation_runtime;

#[path = "tests/entry_counters_runtime.rs"]
mod entry_counters_runtime;

#[path = "tests/madness_runtime.rs"]
mod madness_runtime;

#[path = "tests/aftermath_runtime.rs"]
mod aftermath_runtime;

#[path = "tests/disturb_runtime.rs"]
mod disturb_runtime;

#[path = "tests/casualty_runtime.rs"]
mod casualty_runtime;
#[path = "tests/current_objects_runtime.rs"]
mod current_objects_runtime;
#[path = "tests/damage_is_life_loss_runtime.rs"]
mod damage_is_life_loss_runtime;
#[path = "tests/payment_search_bounds_runtime.rs"]
mod payment_search_bounds_runtime;

#[path = "tests/stack_copy_casting_keywords_runtime.rs"]
mod stack_copy_casting_keywords_runtime;
#[path = "tests/stack_copy_per_target_b27_runtime.rs"]
mod stack_copy_per_target_b27_runtime;

#[path = "tests/reconfigure_runtime.rs"]
mod reconfigure_runtime;

#[path = "tests/keyword_grant_lists_b23_runtime.rs"]
mod keyword_grant_lists_b23_runtime;

#[path = "tests/graveyard_destination_replacement_runtime.rs"]
mod graveyard_destination_replacement_runtime;

#[path = "tests/owner_library_reveal_sequence_runtime.rs"]
mod owner_library_reveal_sequence_runtime;

#[path = "tests/object_predicate_golden.rs"]
mod object_predicate_golden;

#[path = "tests/plan_counter_reflexive_runtime.rs"]
mod plan_counter_reflexive_runtime;

#[path = "tests/disruptor_flute_runtime.rs"]
mod disruptor_flute_runtime;

#[path = "tests/spell_cast_player_scope_runtime.rs"]
mod spell_cast_player_scope_runtime;

#[path = "tests/cards_left_graveyard_aggregation.rs"]
mod cards_left_graveyard_aggregation;

#[path = "tests/quantified_event_subject_runtime.rs"]
mod quantified_event_subject_runtime;

#[path = "tests/received_damage_trigger_runtime.rs"]
mod received_damage_trigger_runtime;

#[path = "tests/simultaneous_event_batch_runtime.rs"]
mod simultaneous_event_batch_runtime;

#[path = "channel_tests.rs"]
mod channel;

#[path = "phasing_priority_tests.rs"]
mod phasing_priority;

#[test]
fn parsed_filtered_discard_alternative_executes_available_and_fallback_modes() {
    struct PreferFilteredDiscard;

    impl DecisionProvider for PreferFilteredDiscard {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Ok(request
                .options
                .iter()
                // Each payable discard choice is labelled with its card name.
                .position(|option| option.label.starts_with("Discard "))
                .unwrap_or(0))
        }
    }

    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Thirst for Knowledge".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{2}{U}".to_string()),
        oracle_text: Some(
            "Draw three cards. Then discard two cards unless you discard an artifact card."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the generic filtered-discard sequence parses");
    assert!(rule_is_executable(&rule));

    let source = test_instance(
        "thirst-for-knowledge",
        test_definition("thirst-for-knowledge", "Instant"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:thirst-for-knowledge".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };

    let mut matching_engine = test_engine(2);
    matching_engine.state.players[0].hand.clear();
    matching_engine.state.players[0].library = vec![
        test_instance(
            "drawn-artifact",
            test_definition("drawn-artifact", "Artifact"),
            "player-0",
        ),
        test_instance(
            "drawn-creature",
            test_definition("drawn-creature", "Creature"),
            "player-0",
        ),
        test_instance(
            "drawn-land",
            test_definition("drawn-land", "Land"),
            "player-0",
        ),
    ];
    matching_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    matching_engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut PreferFilteredDiscard,
        )
        .expect("the available filtered-discard mode resolves");
    assert_eq!(matching_engine.state.players[0].hand.len(), 2);
    assert_eq!(matching_engine.state.players[0].graveyard.len(), 1);
    assert_eq!(
        matching_engine.state.players[0].graveyard[0].instance_id,
        "drawn-artifact"
    );

    let mut fallback_engine = test_engine(2);
    fallback_engine.state.players[0].hand.clear();
    fallback_engine.state.players[0].library = vec![
        test_instance(
            "drawn-creature-a",
            test_definition("drawn-creature-a", "Creature"),
            "player-0",
        ),
        test_instance(
            "drawn-creature-b",
            test_definition("drawn-creature-b", "Creature"),
            "player-0",
        ),
        test_instance(
            "drawn-land-b",
            test_definition("drawn-land-b", "Land"),
            "player-0",
        ),
    ];
    fallback_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    fallback_engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut PreferFilteredDiscard,
        )
        .expect("the unfiltered fallback resolves when no matching card exists");
    assert_eq!(fallback_engine.state.players[0].hand.len(), 1);
    assert_eq!(fallback_engine.state.players[0].graveyard.len(), 2);
}

#[test]
fn parsed_singular_cast_or_activation_mana_restriction_executes() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Avengers Tower".to_string(),
        type_line: "Land".to_string(),
        mana_cost: None,
        oracle_text: Some(
            "{T}: Add one mana of any color. Spend this mana only to cast a Hero spell or to activate an ability of a Hero source."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the singular combined mana restriction parses");
    let source = test_instance(
        "avengers-tower",
        test_definition("avengers-tower", "Land"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:avengers-tower".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("manaAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut engine = test_engine(2);
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the restricted mana is produced");
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    let restriction = engine.state.players[0].mana_pool[0]
        .spend_restriction
        .clone()
        .expect("the produced mana retains its combined restriction");
    assert_eq!(restriction["kind"], "castSpellOrActivateAbility");
    let excluded = CostReservations::new();
    let hero = test_definition("eligible-hero", "Creature - Human Hero");
    let villain = test_definition("ineligible-villain", "Creature - Human Villain");
    assert!(
        engine
            .payment_for_mana_costs(0, &["{G}".to_string()], &excluded, Some(&hero))
            .is_some()
    );
    assert!(
        engine
            .payment_for_mana_costs(0, &["{G}".to_string()], &excluded, Some(&villain))
            .is_none()
    );
    assert!(
        engine
            .payment_for_activation_mana_costs(0, &["{G}".to_string()], &excluded, &hero)
            .is_some()
    );
    assert!(
        engine
            .payment_for_activation_mana_costs(0, &["{G}".to_string()], &excluded, &villain)
            .is_none()
    );
}

#[test]
fn mana_value_parity_filter_uses_the_declared_choice() {
    let mut odd = test_definition("odd-card", "Creature - Hero");
    odd.mana_cost = "{2}{U}".to_string();
    let mut zero = test_definition("zero-card", "Creature - Hero");
    zero.mana_cost.clear();
    let filter = json!({
        "kind": "manaValueParity",
        "parity": {
            "kind": "decisionResult",
            "decisionId": "manaValueParity",
        },
    });

    let odd_choice = BTreeMap::from([(
        "manaValueParity".to_string(),
        Value::String("odd".to_string()),
    )]);
    assert!(matches_card_filter_with_decisions(
        &odd,
        &filter,
        &odd_choice
    ));
    assert!(!matches_card_filter_with_decisions(
        &zero,
        &filter,
        &odd_choice
    ));

    let even_choice = BTreeMap::from([(
        "manaValueParity".to_string(),
        Value::String("even".to_string()),
    )]);
    assert!(!matches_card_filter_with_decisions(
        &odd,
        &filter,
        &even_choice
    ));
    assert!(matches_card_filter_with_decisions(
        &zero,
        &filter,
        &even_choice
    ));
}

#[test]
fn power_up_cost_modifier_and_per_ability_limit_are_executable() {
    let mut definition = test_definition("test-hero", "Creature - Human Hero");
    definition.mana_cost = "{2}{R}".to_string();
    definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "abilityClass": "powerUp",
        "costs": [{ "kind": "payMana", "manaCost": "{6}{R}" }],
        "activationCostModifiers": [{
            "kind": "reduceManaCost",
            "amount": { "kind": "manaCostOf", "object": { "kind": "self" } },
            "condition": { "kind": "sourceFlagSet", "flag": "enteredThisTurn" },
        }],
        "activationLimit": { "kind": "oncePerGameObjectAbility", "id": "powerUp" },
        "effects": [{
            "kind": "putCounters",
            "permanent": { "kind": "self" },
            "counter": "+1/+1",
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let mut hero = test_instance("test-hero", definition, "player-0");
    hero.flags.insert("enteredThisTurn".to_string(), true);

    let mut support_definition = test_definition("power-up-support", "Enchantment");
    support_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [
            {
                "kind": "additionalActivation",
                "objects": {
                    "kind": "permanents",
                    "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "where": null,
                },
                "abilityClass": "powerUp",
                "amount": { "kind": "integer", "value": 1 },
            },
            {
                "kind": "reduceActivationCost",
                "objects": {
                    "kind": "permanents",
                    "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                    "excludeSource": true,
                },
                "abilityClass": "powerUp",
                "amount": { "kind": "integer", "value": 3 },
            },
        ],
    })];

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        hero,
        test_instance("power-up-support", support_definition, "player-0"),
        mana_source("wastes-a", "Basic Land - Wastes", "{C}", None),
    ];

    engine.state.rule_modifiers.push(json!({
        "kind": "prohibitAbilityClassActivationDuringTurn",
        "playerId": "player-0",
        "abilityClass": "powerUp",
        "turnNumber": engine.state.turn_number,
    }));
    assert!(engine.legal_priority_actions(0).into_iter().all(|action| {
        action.kind != ActionKind::ActivateAbility
            || action.card_instance_id.as_deref() != Some("test-hero")
    }));
    engine.state.rule_modifiers.clear();

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("test-hero")
        })
        .expect("the source and static reductions reduce {6}{R} to the payable cost {1}");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(3))
        .expect("the reduced power-up activation is payable");

    assert_eq!(
        engine.state.players[0].battlefield[0]
            .flags
            .get("powerUp:ability:0:use:1"),
        Some(&true)
    );
    engine.state.players[0].battlefield[2].tapped = false;
    let second_action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("test-hero")
        })
        .expect("the static modifier permits one additional activation");
    engine
        .apply_priority_action(&second_action, &mut RandomAi::seeded(4))
        .expect("the additional power-up activation is payable");
    assert_eq!(
        engine.state.players[0].battlefield[0]
            .flags
            .get("powerUp:ability:0:use:2"),
        Some(&true)
    );
    engine.state.players[0].battlefield[2].tapped = false;
    assert!(engine.legal_priority_actions(0).into_iter().all(|action| {
        action.card_instance_id.as_deref() != Some("test-hero")
            || action.kind != ActionKind::ActivateAbility
    }));
}

#[test]
fn teamwork_payment_context_only_enqueues_the_qualified_tap_trigger() {
    let mut definition = test_definition("teamwork-agent", "Creature - Human Hero");
    definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "permanentTapped", "object": { "kind": "self" } },
        "condition": { "kind": "sourceFlagSet", "flag": "paidTeamworkCost" },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let agent = test_instance("teamwork-agent", definition, "player-0");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![agent.clone()];

    engine.enqueue_permanent_tapped_triggers(&agent);
    assert!(engine.state.stack.is_empty());

    let mut teamwork_event_source = agent;
    teamwork_event_source
        .flags
        .insert("paidTeamworkCost".to_string(), true);
    engine.enqueue_permanent_tapped_triggers(&teamwork_event_source);
    assert_eq!(engine.state.stack.len(), 1);
}

#[test]
fn loop_shortcut_missing_reused_choice_falls_back_without_panicking() {
    let reused_action = LegalAction {
        id: "choose:room:runestone".to_string(),
        kind: ActionKind::ChooseResolution,
        player_id: "player-0".to_string(),
        label: "Choose Runestone Caverns".to_string(),
        card_instance_id: Some("dungeon".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([(
            "room".to_string(),
            Value::String("Runestone Caverns".to_string()),
        )]),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    };
    let request = EngineDecisionRequest {
        decided_by_player_id: None,
        id: "resolution:room".to_string(),
        kind: DecisionKind::ResolutionChoice,
        player_id: "player-0".to_string(),
        source_card: None,
        source_card_instance_id: Some("dungeon".to_string()),
        choice: None,
        options: vec![LegalAction {
            id: "choose:room:graveyard".to_string(),
            label: "Choose Muiral's Graveyard".to_string(),
            decisions: BTreeMap::from([(
                "room".to_string(),
                Value::String("Muiral's Graveyard".to_string()),
            )]),
            ..reused_action.clone()
        }],
    };
    let reused = ReusedLoopChoice {
        option_index: 0,
        action: reused_action,
    };

    assert_eq!(
        LoopShortcutDecisionProvider::reusable_option_index(&request, &reused,),
        None
    );
}

#[test]
fn linked_exiled_card_mana_value_fixes_activated_x_declarations() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "arcanist-source",
        test_definition("arcanist-source", "Creature - Human Wizard"),
        "player-0",
    );
    let mut instant_definition = test_definition("linked-spell", "Instant");
    instant_definition.mana_cost = "{2}{U}".to_string();
    engine.state.players[0].battlefield.push(source);
    engine.state.players[0].exile.push(test_instance(
        "linked-spell",
        instant_definition,
        "player-0",
    ));
    engine.state.rule_modifiers.push(json!({
        "kind": "exiledWithSource",
        "sourceCardInstanceId": "arcanist-source",
        "cardInstanceId": "linked-spell",
    }));
    let rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [
            { "kind": "payMana", "manaCost": "{X}" },
            { "kind": "tap", "object": { "kind": "self" } },
        ],
        "activationXValue": {
            "kind": "manaValueOf",
            "object": { "kind": "cardExiledWithSource" },
        },
        "effects": [{
            "kind": "untapPermanent",
            "permanent": { "kind": "self" },
        }],
    });

    let declarations = engine
        .declarations_for_activated_rule(&rule, "player-0", "arcanist-source")
        .expect("linked X declarations are generated");
    assert_eq!(declarations.len(), 1);
    assert_eq!(declarations[0].decisions["xValue"], 3);
}

#[test]
fn defined_x_reads_the_source_counters_when_the_ability_is_activated() {
    // `{X}{X}, {T}: ... X is the number of pin counters on this artifact.`
    // (CR 107.3, 602.2b): the definition fixes X instead of a chosen value.
    let mut engine = test_engine(2);
    let mut source = test_instance(
        "doll-source",
        test_definition("doll-source", "Artifact"),
        "player-0",
    );
    source.counters.insert("pin".to_string(), 2);
    engine.state.players[0].battlefield.push(source);
    let rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [
            { "kind": "payMana", "manaCost": "{X}{X}" },
            { "kind": "tap", "object": { "kind": "self" } },
        ],
        "declaration": { "kind": "castingDeclaration", "decisions": [] },
        "activationXValue": {
            "kind": "countCounters",
            "object": { "kind": "self" },
            "counter": "pin",
        },
        "effects": [{
            "kind": "untapPermanent",
            "permanent": { "kind": "self" },
        }],
    });

    let declarations = engine
        .declarations_for_activated_rule(&rule, "player-0", "doll-source")
        .expect("defined X declarations are generated");
    assert_eq!(declarations.len(), 1);
    assert_eq!(declarations[0].decisions["xValue"], 2);
}

#[test]
fn hob_batch10_conditional_flash_requires_the_declared_permanent() {
    let mut spell = test_definition("company", "Creature - Human Citizen");
    spell.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "flashIfControls",
            "where": { "kind": "subtypeContains", "value": "Human" },
        },
    })];
    let mut engine = test_engine(2);

    assert!(!engine.card_casts_with_static_flash("player-0", &spell, "hand"));
    engine.state.players[0].battlefield.push(test_instance(
        "human",
        test_definition("human", "Creature - Human"),
        "player-0",
    ));
    assert!(engine.card_casts_with_static_flash("player-0", &spell, "hand"));
    assert!(!engine.card_casts_with_static_flash("player-1", &spell, "hand"));
    assert!(!engine.card_casts_with_static_flash("player-0", &spell, "graveyard"));
}

#[test]
fn hob_batch10_attack_restriction_counts_other_matching_permanents() {
    let mut company = test_definition("warg-company", "Creature - Wolf");
    company.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        // "can't attack unless you control two or more other Wolves" is a
        // conditional keyword grant over the shared count and comparison.
        "modifiers": [{
            "kind": "grantKeyword",
            "objects": { "kind": "self" },
            "keyword": "cantAttack",
            "condition": {
                "kind": "compare",
                "operator": "<",
                "left": {
                    "kind": "countPermanents",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "where": { "kind": "subtypeContains", "value": "Wolf" },
                    "excludeSource": true,
                },
                "right": { "kind": "integer", "value": 2 },
            },
        }],
    })];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance("warg-company", company, "player-0")];
    // The source exclusion authenticates the live source by its zone
    // incarnation, which a fixture object receives on admission.
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let can_attack = |engine: &GameEngine| {
        engine
            .legal_attacker_actions(&BTreeSet::new())
            .iter()
            .any(|action| {
                action.kind == ActionKind::DeclareAttacker
                    && action.attacker_id.as_deref() == Some("warg-company")
            })
    };

    assert!(!can_attack(&engine));
    for index in 0..2 {
        engine.state.players[0].battlefield.push(test_instance(
            &format!("wolf-{index}"),
            test_definition(&format!("wolf-{index}"), "Creature - Wolf"),
            "player-0",
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(can_attack(&engine));
}

#[test]
fn hob_batch10_counter_trigger_without_a_counter_name_matches_any_counter() {
    let mut source = test_definition("counter-watcher", "Creature - Goblin");
    source.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "countersPlaced",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "subtypeContains", "value": "Goblin" },
        },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "abilityController" },
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance("counter-watcher", source, "player-0"),
        test_instance(
            "other-goblin",
            test_definition("other-goblin", "Creature - Goblin"),
            "player-0",
        ),
    ];

    assert_eq!(
        engine.put_counters_on_permanent("other-goblin", "stun", 1),
        1
    );
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].decisions["counterCount"], 1);
}

#[test]
fn hob_batch10_card_candidates_can_match_a_controlled_legendarys_name() {
    let mut engine = test_engine(2);
    let mut matching = test_definition("matching", "Legendary Creature - Dwarf");
    matching.name = "Thorin Oakenshield".to_string();
    let mut different = test_definition("different", "Legendary Creature - Dwarf");
    different.name = "Dain Ironfoot".to_string();
    engine.state.players[0].hand = vec![
        test_instance("matching-hand", matching.clone(), "player-0"),
        test_instance("different-hand", different, "player-0"),
    ];
    engine.state.players[0].battlefield.push(test_instance(
        "matching-battlefield",
        matching,
        "player-0",
    ));
    let candidates = json!({
        "kind": "cards",
        "zone": {
            "kind": "hand",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        },
        "where": { "kind": "isLegendary" },
        "sameNameAsControlledLegendary": true,
    });

    assert_eq!(
        engine.target_candidates("player-0", &candidates),
        Some(vec![TargetRef::Card {
            instance_id: "matching-hand".to_string(),
        }])
    );
}

#[test]
fn hob_batch10_parsed_typecycling_searches_for_the_declared_subtype() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Hobbit Hole".to_string(),
        type_line: "Land".to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(
            "Halflingcycling {4} ({4}, Discard this card: Search your library for a Halfling card, reveal it, put it into your hand, then shuffle.)"
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect::<Vec<_>>();
    assert_eq!(rules.len(), 1);
    assert!(rule_is_executable(&rules[0]));

    let mut hole = test_definition("hobbit-hole", "Land");
    hole.name = "Hobbit Hole".to_string();
    hole.rules = rules;
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].hand = vec![test_instance("hobbit-hole", hole, "player-0")];
    engine.state.players[0].library = vec![
        test_instance(
            "ordinary-creature",
            test_definition("ordinary-creature", "Creature - Dwarf"),
            "player-0",
        ),
        test_instance(
            "halfling",
            test_definition("halfling", "Creature - Halfling"),
            "player-0",
        ),
    ];
    engine.state.players[0].battlefield = (0..4)
        .map(|index| mana_source(&format!("land-{index}"), "Basic Land - Plains", "{W}", None))
        .collect();

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.decisions.get("typecycling") == Some(&Value::Bool(true)))
        .expect("typecycling is a legal hand activation");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("typecycling pays, discards, and creates its stack ability");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "hobbit-hole")
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardTypecycled")
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("typecycling resolves its generic library search");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "halfling")
    );
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "ordinary-creature")
    );
}

#[test]
fn canonical_gap_selectors_are_supported() {
    let stack_objects = json!({
        "kind": "stackObjects",
        "where": {
            "kind": "or",
            "operands": [
                { "kind": "cardTypeContains", "value": "Artifact" },
                { "kind": "cardTypeContains", "value": "Enchantment" }
            ]
        }
    });
    assert!(target_candidates_supported(&stack_objects));

    let legendary = json!({ "kind": "isLegendary" });
    assert!(card_filter_supported(&legendary));
    let mut definition = test_definition("legendary-test", "Legendary Creature - Elf");
    definition.name = "Legendary Test".to_string();
    assert!(matches_card_filter(&definition, &legendary));

    assert!(player_reference_supported(&json!({
        "kind": "opponentsOf",
        "player": {
            "kind": "controllerOf",
            "object": { "kind": "self" }
        }
    })));
}

#[test]
fn hob_batch9_optional_payment_performs_effects_without_an_extra_trigger() {
    let mut engine = test_engine(2);
    engine.state.players[0]
        .counters
        .insert("energy".to_string(), 2);
    engine.state.players[0].hand.clear();
    engine.state.players[0].library = vec![test_instance(
        "drawn-card",
        test_definition("drawn-card", "Sorcery"),
        "player-0",
    )];
    let source = test_instance(
        "optional-payment-source",
        test_definition("optional-payment-source", "Creature"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:optional-payment".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "optionalPayCostPerformEffects",
        "player": { "kind": "abilityController" },
        "cost": {
            "kind": "payPlayerCounters",
            "player": { "kind": "abilityController" },
            "counter": "energy",
            "count": { "kind": "integer", "value": 2 },
        },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "abilityController" },
            "count": { "kind": "integer", "value": 1 },
        }],
    });
    assert!(effect_supported(&effect));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the optional payment and immediate effects resolve");

    assert_eq!(engine.state.players[0].counters.get("energy"), Some(&0));
    assert_eq!(engine.state.players[0].hand[0].instance_id, "drawn-card");
    assert!(engine.state.stack.is_empty());
}

#[test]
fn hob_batch9_graveyard_trigger_can_pay_and_return_its_source_to_hand() {
    let mut engine = test_engine(2);
    engine.state.players[0]
        .counters
        .insert("energy".to_string(), 1);
    let mut definition = test_definition("graveyard-landfall", "Creature - Elf");
    definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "triggerZone": "graveyard",
        "event": {
            "kind": "permanentEntered",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Land" },
        },
        "effects": [{
            "kind": "optionalPayCostPerformEffects",
            "player": { "kind": "abilityController" },
            "cost": {
                "kind": "payPlayerCounters",
                "player": { "kind": "abilityController" },
                "counter": "energy",
                "count": { "kind": "integer", "value": 1 },
            },
            "effects": [{ "kind": "moveAbilitySourceToHand" }],
        }],
    })];
    engine.state.players[0].graveyard.push(test_instance(
        "graveyard-landfall",
        definition,
        "player-0",
    ));
    let land = test_instance(
        "entered-land",
        test_definition("entered-land", "Land - Forest"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(land.clone());

    engine.enqueue_enter_battlefield_triggers(&land);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the graveyard landfall trigger resolves");

    assert!(engine.state.players[0].graveyard.is_empty());
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "graveyard-landfall")
    );
}

#[test]
fn hob_batch9_returned_source_replaces_types_and_preserves_supertypes() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "typed-return-source",
        test_definition("typed-return-source", "Legendary Creature - Troll"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(source.clone());
    let stack_object = StackObject {
        id: "stack:typed-return".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "setPermanentCardTypes",
        "object": { "kind": "self" },
        "cardTypes": ["Artifact"],
        "removeSubtypes": true,
    });
    assert!(effect_supported(&effect));

    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the replacement card types are applied");

    let permanent = &engine.state.players[0].battlefield[0];
    assert_eq!(permanent.definition.type_line, "Legendary Artifact");
    assert_eq!(permanent.definition.power, None);
    assert_eq!(permanent.definition.toughness, None);
}

#[test]
fn hob_batch9_bound_damage_recipient_is_filtered_before_destruction() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "damage-source",
        test_definition("damage-source", "Artifact - Equipment"),
        "player-0",
    );
    let dragon = test_instance(
        "dragon-recipient",
        test_definition("dragon-recipient", "Creature - Dragon"),
        "player-1",
    );
    engine.state.players[1].battlefield.push(dragon);
    let stack_object = StackObject {
        id: "stack:damage-source".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "damageTarget".to_string(),
            TargetRef::Permanent {
                instance_id: "dragon-recipient".to_string(),
            },
        )]),
    };
    let effects = json!([
        {
            "kind": "dealDamage",
            "source": { "kind": "self" },
            "amount": { "kind": "integer", "value": 1 },
            "recipient": { "kind": "chosenTarget", "id": "damageTarget" },
            "bindRecipientAs": "damagedObjects",
        },
        {
            "kind": "destroyPermanent",
            "permanent": {
                "kind": "filterObjects",
                "objects": { "kind": "boundObjects", "binding": "damagedObjects" },
                "where": { "kind": "subtypeContains", "value": "Dragon" },
            },
        },
    ]);
    assert!(effects.as_array().unwrap().iter().all(effect_supported));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the linked damage and destruction resolve");

    assert!(engine.permanent_position("dragon-recipient").is_none());
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "dragon-recipient")
    );
}

struct EmeritusDecisionProvider;

impl DecisionProvider for EmeritusDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let selected = match request.kind {
            DecisionKind::Attackers => request
                .options
                .iter()
                .position(|action| action.kind == ActionKind::DeclareAttacker)
                .or_else(|| {
                    request
                        .options
                        .iter()
                        .position(|action| action.kind == ActionKind::FinishAttackers)
                }),
            DecisionKind::Priority => request
                .options
                .iter()
                .position(|action| action.kind == ActionKind::PassPriority),
            DecisionKind::ResolutionChoice => request.options.len().checked_sub(1),
            _ => Some(0),
        };
        selected.ok_or_else(|| EngineError::new("test decision has no matching option"))
    }
}

/// CR 701.49a lets the venturing player choose any dungeon from outside the
/// game, including the canonical built-in pieces. A fixture that expects a
/// particular dungeon names it explicitly instead of relying on option order;
/// every other decision falls back to `EmeritusDecisionProvider`.
struct NamedOptionDecisionProvider {
    option: &'static str,
}

impl DecisionProvider for NamedOptionDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let named = request.options.iter().position(|action| {
            action.kind == ActionKind::ChooseResolution
                && action.decisions.values().any(|value| {
                    value
                        .as_array()
                        .is_some_and(|values| values.len() == 1 && values[0] == self.option)
                })
        });
        match named {
            Some(index) => Ok(index),
            None => EmeritusDecisionProvider.choose(state, request),
        }
    }
}

struct PassageDecisionProvider;

impl DecisionProvider for PassageDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| {
                action.label == "Choose Island" || action.kind == ActionKind::DeclinePayment
            })
            .ok_or_else(|| EngineError::new("test decision has no matching option"))
    }
}

struct CastSpellDecisionProvider;

impl DecisionProvider for CastSpellDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| action.kind == ActionKind::CastSpell)
            .or_else(|| request.options.len().checked_sub(1))
            .ok_or_else(|| EngineError::new("test decision has no option"))
    }
}

struct WardDecisionProvider {
    pay: bool,
}

impl DecisionProvider for WardDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind == DecisionKind::ResolutionChoice {
            let kind = if self.pay {
                ActionKind::ChooseResolution
            } else {
                ActionKind::DeclinePayment
            };
            return request
                .options
                .iter()
                .position(|action| action.kind == kind)
                .ok_or_else(|| EngineError::new("requested ward choice is unavailable"));
        }
        Ok(0)
    }
}

struct RepeatingPriorityDecisionProvider;

impl DecisionProvider for RepeatingPriorityDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let preferred = if request.kind == DecisionKind::Priority && state.stack.is_empty() {
            ActionKind::ActivateAbility
        } else {
            ActionKind::PassPriority
        };
        request
            .options
            .iter()
            .position(|action| action.kind == preferred)
            .or_else(|| {
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority)
            })
            .ok_or_else(|| EngineError::new("repeating test decision has no option"))
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

#[derive(Default)]
struct CountedLoopDecisionProvider {
    number_requests: usize,
}

impl DecisionProvider for CountedLoopDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let preferred = if request.kind == DecisionKind::Priority && state.stack.is_empty() {
            ActionKind::ActivateAbility
        } else {
            ActionKind::PassPriority
        };
        request
            .options
            .iter()
            .position(|action| action.kind == preferred)
            .or_else(|| {
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority)
            })
            .ok_or_else(|| EngineError::new("counted loop test decision has no option"))
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        assert_eq!(decision_number_bounds(request), Some((0, 100)));
        self.number_requests += 1;
        Ok(3)
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

#[derive(Default)]
struct CountedCastLoopDecisionProvider {
    number_requests: usize,
}

impl DecisionProvider for CountedCastLoopDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let preferred = if request.kind == DecisionKind::Priority && state.stack.is_empty() {
            ActionKind::CastSpell
        } else {
            ActionKind::PassPriority
        };
        request
            .options
            .iter()
            .position(|action| action.kind == preferred)
            .or_else(|| {
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority)
            })
            .ok_or_else(|| EngineError::new("counted cast loop test has no option"))
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        assert_eq!(decision_number_bounds(request), Some((0, 100)));
        self.number_requests += 1;
        Ok(3)
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

#[derive(Default)]
struct MultipleBlockersDecisionProvider {
    attackers_declared: usize,
    blockers_declared: usize,
    saw_attack_assignment: bool,
    saw_block_assignment: bool,
}

impl DecisionProvider for MultipleBlockersDecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        match request.kind {
            DecisionKind::Attackers => {
                if self.attackers_declared == 0 {
                    self.attackers_declared += 1;
                    return request
                        .options
                        .iter()
                        .position(|action| {
                            action.kind == ActionKind::DeclareAttacker
                                && action.attacker_id.as_deref() == Some("attacker")
                        })
                        .ok_or_else(|| EngineError::new("attacker action is unavailable"));
                }
                let serialized = serde_json::to_value(state)
                    .map_err(|error| EngineError::new(error.to_string()))?;
                self.saw_attack_assignment = serialized["combat"]["attackers"][0]["attackerId"]
                    == "attacker"
                    && serialized["combat"]["attackers"][0]["defender"]["player"]["playerId"]
                        == "player-1";
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::FinishAttackers)
                    .ok_or_else(|| EngineError::new("finish attackers is unavailable"))
            }
            DecisionKind::Blockers => {
                if self.blockers_declared < 2 {
                    let blocker_id = if self.blockers_declared == 0 {
                        "blocker-a"
                    } else {
                        "blocker-b"
                    };
                    if self.blockers_declared == 1 {
                        let serialized = serde_json::to_value(state)
                            .map_err(|error| EngineError::new(error.to_string()))?;
                        self.saw_block_assignment = serialized["combat"]["blockers"][0]["blockerId"]
                            == "blocker-a"
                            && serialized["combat"]["blockers"][0]["attackerId"] == "attacker";
                    }
                    self.blockers_declared += 1;
                    return request
                        .options
                        .iter()
                        .position(|action| {
                            action.kind == ActionKind::DeclareBlocker
                                && action.blocker_id.as_deref() == Some(blocker_id)
                                && action.attacker_id.as_deref() == Some("attacker")
                        })
                        .ok_or_else(|| {
                            EngineError::new(format!(
                                "{blocker_id} cannot block the already-blocked attacker"
                            ))
                        });
                }
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::FinishBlockers)
                    .ok_or_else(|| EngineError::new("finish blockers is unavailable"))
            }
            DecisionKind::CombatDamage => request
                .options
                .iter()
                .position(|action| {
                    action.decisions["combatDamageAssignments"]["blocker-a"] == 3
                        && action.decisions["combatDamageAssignments"]["blocker-b"] == 1
                })
                .ok_or_else(|| EngineError::new("expected combat-damage division is unavailable")),
            DecisionKind::Priority => {
                let serialized = serde_json::to_value(state)
                    .map_err(|error| EngineError::new(error.to_string()))?;
                if serialized["combat"]["attackers"][0]["attackerId"] == "attacker"
                    && serialized["combat"]["attackers"][0]["defender"]["player"]["playerId"]
                        == "player-1"
                {
                    self.saw_attack_assignment = true;
                }
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority)
                    .ok_or_else(|| EngineError::new("pass priority is unavailable"))
            }
            _ => Ok(0),
        }
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

fn test_definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: "{0}".to_string(),
        name: id.to_string(),
        power: has_card_type_name(type_line, "creature").then(|| "2".to_string()),
        rules: Vec::new(),
        toughness: has_card_type_name(type_line, "creature").then(|| "2".to_string()),
        type_line: type_line.to_string(),
    }
}

fn has_card_type_name(type_line: &str, card_type: &str) -> bool {
    type_line
        .split(|character: char| !character.is_alphabetic())
        .any(|word| word.eq_ignore_ascii_case(card_type))
}

fn test_instance(instance_id: &str, definition: CardDefinition, owner: &str) -> CardInstance {
    let mut instance = card_instance(owner, &definition, 0);
    instance.instance_id = instance_id.to_string();
    instance
}

/// Target designation for a fixture-built stack object: casting, activation
/// and trigger placement capture each chosen target's object identity when
/// the target is chosen (CR 601.2c, 602.2b, 603.3d). A fixture that builds
/// the object directly performs that step here, while its targets are legal.
fn designate_fixture_targets(engine: &GameEngine, stack_object: &mut StackObject) {
    for (target_id, target) in stack_object.targets.clone() {
        engine
            .capture_target_incarnation(&mut stack_object.decisions, &target_id, &target)
            .expect("fixture target is designated");
    }
}

/// Designates the targets of the stack object a fixture just pushed.
fn designate_fixture_stack_targets(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut object = engine
        .state
        .stack
        .pop()
        .expect("a fixture stack object was pushed");
    designate_fixture_targets(engine, &mut object);
    engine.state.stack.push(object);
}

/// Runs an already designated stack object's effect program directly, inside
/// the single resolution-start target legality snapshot that resolution takes
/// before its first effect (CR 608.2b).
fn execute_designated_effects<P: DecisionProvider>(
    engine: &mut GameEngine,
    effects: &Value,
    stack_object: &StackObject,
    bindings: &mut BTreeMap<String, RuntimeBinding>,
    decisions: &mut BTreeMap<String, Value>,
    provider: &mut P,
) -> Result<(), EngineError> {
    let context = engine.target_numeric_context(stack_object);
    engine.with_target_numeric_context(context, |engine| {
        engine.execute_effects(effects, stack_object, bindings, decisions, provider)
    })
}

/// Fixture adapter for tests that run a fixture-built stack object's effect
/// program directly instead of resolving it from the stack: completes fixture
/// admission, lets an ability adopt its source's incarnation, designates the
/// targets and then executes from the resolution-start snapshot.
fn execute_effects_at_resolution_start<P: DecisionProvider>(
    engine: &mut GameEngine,
    effects: &Value,
    stack_object: &StackObject,
    bindings: &mut BTreeMap<String, RuntimeBinding>,
    decisions: &mut BTreeMap<String, Value>,
    provider: &mut P,
) -> Result<(), EngineError> {
    engine.admit_explicit_test_fixture_objects()?;
    let mut stack_object = stack_object.clone();
    if !super::card_zone_transition::stack_requires_checkpoint(&stack_object) {
        engine.adopt_fixture_ability_source_identity(&mut stack_object.card)?;
    }
    designate_fixture_targets(engine, &mut stack_object);
    execute_designated_effects(
        engine,
        effects,
        &stack_object,
        bindings,
        decisions,
        provider,
    )
}

fn test_engine(player_count: usize) -> GameEngine {
    let filler = test_definition("filler", "Basic Land - Plains");
    GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: (0..player_count)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        73,
    )
    .expect("test setup is valid")
}

#[test]
fn revealed_hand_memory_persists_until_a_hidden_hand_to_library_move() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![
        test_instance(
            "known-hand-card",
            test_definition("known-hand-card", "Instant"),
            "player-0",
        ),
        test_instance(
            "other-hand-card",
            test_definition("other-hand-card", "Sorcery"),
            "player-0",
        ),
    ];
    let stack_object = StackObject {
        id: "stack:hand-memory".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "hand-memory-source",
            test_definition("hand-memory-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let reveal = json!({
        "kind": "revealHand",
        "player": { "kind": "abilityController" },
        "duration": { "kind": "untilEndOfCurrentTurn" },
    });
    engine
        .execute_effect(
            &reveal,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the hand reveal is remembered");
    let known = engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| value_kind(modifier) == Some("knownHandCards"))
        .expect("the revealed hand snapshot is retained");
    assert_eq!(
        known["cardInstanceIds"],
        json!(["known-hand-card", "other-hand-card"])
    );
    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| value_kind(modifier) != Some("revealedHand"))
    );

    let mut bindings = BTreeMap::from([(
        "brainstormCards".to_string(),
        RuntimeBinding::Objects(vec!["known-hand-card".to_string()]),
    )]);
    let move_to_library = json!({
        "kind": "moveCards",
        "cards": { "kind": "boundObjects", "binding": "brainstormCards" },
        "to": {
            "kind": "library",
            "player": { "kind": "abilityController" },
            "position": "top",
        },
        "order": { "kind": "random" },
    });
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &move_to_library,
            None,
            &stack_object,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the hidden hand-to-library move resolves");

    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| value_kind(modifier) != Some("knownHandCards"))
    );
    assert_eq!(
        engine.state.players[0]
            .hand
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        vec!["other-hand-card"]
    );
    assert_eq!(
        engine.state.players[0]
            .library
            .last()
            .map(|card| card.instance_id.as_str()),
        Some("known-hand-card")
    );
}

#[test]
fn looked_at_hand_memory_is_private_to_the_viewer_and_tracks_existing_cards() {
    let mut engine = test_engine(2);
    engine.state.players[1].hand = vec![
        test_instance(
            "peacekeeper-known-a",
            test_definition("peacekeeper-known-a", "Instant"),
            "player-1",
        ),
        test_instance(
            "peacekeeper-known-b",
            test_definition("peacekeeper-known-b", "Creature - Human"),
            "player-1",
        ),
    ];

    engine.remember_looked_at_hand("player-1", "player-0");

    let known = engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| value_kind(modifier) == Some("knownHandCards"))
        .expect("Anointed Peacekeeper remembers the inspected hand");
    assert_eq!(known["playerId"], "player-1");
    assert_eq!(known["viewerId"], "player-0");
    assert_eq!(
        known["cardInstanceIds"],
        json!(["peacekeeper-known-a", "peacekeeper-known-b"])
    );
}

#[test]
fn alternative_hand_exile_cast_actions_name_their_distinct_payment_choices() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Unmask".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{3}{B}".to_string()),
        oracle_text: Some(
            "You may exile a black card from your hand rather than pay this spell's mana cost."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let mut unmask_definition = test_definition("unmask", "Sorcery");
    unmask_definition.name = "Unmask".to_string();
    unmask_definition.mana_cost = "{3}{B}".to_string();
    unmask_definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    assert!(unmask_definition.rules.iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility") && alternative_cost_supported(&rule["ability"])
    }));
    unmask_definition.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    }));

    let mut grief_definition = test_definition("grief", "Creature - Elemental Incarnation");
    grief_definition.name = "Grief".to_string();
    grief_definition.mana_cost = "{2}{B}{B}".to_string();
    let mut thoughtseize_definition = test_definition("thoughtseize", "Sorcery");
    thoughtseize_definition.name = "Thoughtseize".to_string();
    thoughtseize_definition.mana_cost = "{B}".to_string();
    let mut plains_definition = test_definition("plains", "Basic Land - Plains");
    plains_definition.name = "Plains".to_string();
    plains_definition.mana_cost.clear();

    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = vec![
        test_instance("unmask", unmask_definition, "player-0"),
        test_instance("grief", grief_definition, "player-0"),
        test_instance("thoughtseize", thoughtseize_definition, "player-0"),
        test_instance("plains", plains_definition, "player-0"),
    ];
    engine.state.players[0].mana_pool = ["C", "C", "C", "B"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();

    let cast_actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("unmask")
        })
        .collect::<Vec<_>>();
    assert_eq!(cast_actions.len(), 3, "actions: {cast_actions:#?}");
    assert!(cast_actions.iter().any(|action| {
        action.decisions.get("useAlternativeCost") == Some(&Value::Bool(false))
            && action.label.ends_with("pay {3}{B}")
    }));
    assert!(cast_actions.iter().any(|action| {
        action.decisions.get("alternativeExileCard") == Some(&json!("grief"))
            && action.label.ends_with("exile Grief from hand")
    }));
    assert!(cast_actions.iter().any(|action| {
        action.decisions.get("alternativeExileCard") == Some(&json!("thoughtseize"))
            && action.label.ends_with("exile Thoughtseize from hand")
    }));
    let labels = cast_actions
        .iter()
        .map(|action| action.label.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(labels.len(), cast_actions.len());
}

#[test]
fn parsed_counted_lord_bonus_tracks_only_matching_controlled_permanents() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Dwarf Lord".to_string(),
        type_line: "Legendary Creature - Dwarf Noble".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some(
            "Other Dwarves you control get +1/+0 for each artifact token you control.".to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the counted lord static ability parses");
    assert!(rule_is_executable(&rule));

    let mut source_definition = test_definition("counted-lord", "Legendary Creature - Dwarf Noble");
    source_definition.rules = vec![rule];
    let source = test_instance("counted-lord", source_definition, "player-0");
    let dwarf = test_instance(
        "other-dwarf",
        test_definition("other-dwarf", "Creature - Dwarf Warrior"),
        "player-0",
    );
    let human = test_instance(
        "unaffected-human",
        test_definition("unaffected-human", "Creature - Human"),
        "player-0",
    );
    let mut token_definition = test_definition("artifact-token", "Artifact - Treasure");
    token_definition.is_token = true;
    let first_token = test_instance("artifact-token-1", token_definition.clone(), "player-0");
    let second_token = test_instance("artifact-token-2", token_definition, "player-0");
    let ordinary_artifact = test_instance(
        "ordinary-artifact",
        test_definition("ordinary-artifact", "Artifact"),
        "player-0",
    );

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        source,
        dwarf,
        human,
        first_token,
        second_token,
        ordinary_artifact,
    ];
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[0]),
        2
    );
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[1]),
        4
    );
    assert_eq!(
        engine.current_toughness(&engine.state.players[0].battlefield[1]),
        2
    );
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[2]),
        2
    );

    engine.state.players[0].battlefield.remove(3);
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[1]),
        3
    );
}

#[test]
fn parsed_linked_global_destruction_gains_life_for_actual_destructions_only() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Plate Stacker".to_string(),
        type_line: "Legendary Creature - Dwarf Warrior".to_string(),
        mana_cost: Some("{3}{W}".to_string()),
        oracle_text: Some(
            "When Test Plate Stacker enters, destroy all artifacts and enchantments your opponents control. You gain 1 life for each permanent destroyed this way."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the linked global destruction trigger parses");
    assert!(rule_is_executable(&rule));

    let source = test_instance(
        "plate-stacker",
        test_definition("plate-stacker", "Legendary Creature - Dwarf Warrior"),
        "player-0",
    );
    let mut indestructible = test_definition("indestructible-artifact", "Artifact");
    indestructible.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "indestructible" },
    })];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        source.clone(),
        test_instance(
            "friendly-artifact",
            test_definition("friendly-artifact", "Artifact"),
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield = vec![
        test_instance(
            "destroyed-artifact",
            test_definition("destroyed-artifact", "Artifact"),
            "player-1",
        ),
        test_instance(
            "destroyed-enchantment",
            test_definition("destroyed-enchantment", "Enchantment"),
            "player-1",
        ),
        test_instance("indestructible-artifact", indestructible, "player-1"),
        test_instance(
            "unmatched-creature",
            test_definition("unmatched-creature", "Creature"),
            "player-1",
        ),
    ];
    let trigger = StackObject {
        id: "stack:plate-stacker".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut bindings = BTreeMap::new();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &rule["effects"],
            &trigger,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("global destruction and linked life gain resolve");

    assert_eq!(engine.state.players[0].life, 22);
    // The compiler-assigned result binding of the destroy action (CR 608.2c).
    assert!(matches!(
        bindings.get("actionResult:0"),
        Some(RuntimeBinding::Objects(objects)) if objects.len() == 2
    ));
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "friendly-artifact")
    );
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "indestructible-artifact")
    );
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "unmatched-creature")
    );
}

#[test]
fn parsed_controller_turn_equipped_keywords_follow_turn_and_attachment_state() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Lances".to_string(),
        type_line: "Artifact".to_string(),
        mana_cost: Some("{2}{W}".to_string()),
        oracle_text: Some(
            "During your turn, creatures you control that are equipped have first strike and vigilance."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the controller-turn equipped keyword ability parses");
    assert!(rule_is_executable(&rule));

    let mut source_definition = test_definition("lances", "Artifact");
    source_definition.rules = vec![rule];
    let source = test_instance("lances", source_definition, "player-0");
    let equipped = test_instance(
        "equipped-creature",
        test_definition("equipped-creature", "Creature - Dwarf"),
        "player-0",
    );
    let unequipped = test_instance(
        "unequipped-creature",
        test_definition("unequipped-creature", "Creature - Dwarf"),
        "player-0",
    );
    let mut equipment = test_instance(
        "test-equipment",
        test_definition("test-equipment", "Artifact - Equipment"),
        "player-0",
    );
    equipment.attached_to = Some("equipped-creature".to_string());
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![source, equipped, unequipped, equipment];
    engine.state.active_player = 0;

    assert!(engine.permanent_has_keyword(&engine.state.players[0].battlefield[1], "firstStrike"));
    assert!(engine.permanent_has_keyword(&engine.state.players[0].battlefield[1], "vigilance"));
    assert!(!engine.permanent_has_keyword(&engine.state.players[0].battlefield[2], "vigilance"));

    engine.state.active_player = 1;
    assert!(!engine.permanent_has_keyword(&engine.state.players[0].battlefield[1], "firstStrike"));
    assert!(!engine.permanent_has_keyword(&engine.state.players[0].battlefield[1], "vigilance"));
}

#[test]
fn parsed_temporary_and_noncombat_damage_triggers_execute_with_correct_lifetimes() {
    let hall = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Dragon Hall".to_string(),
        type_line: "Artifact".to_string(),
        mana_cost: Some("{3}".to_string()),
        oracle_text: Some(
            "{1}, {T}: Until end of turn, target creature gains \"Whenever this creature deals combat damage to a player, create a Treasure token.\""
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let hall_rule = hall.abilities[0]
        .rule
        .clone()
        .expect("the temporary trigger activation parses");
    let hall_source = test_instance(
        "test-dragon-hall",
        test_definition("test-dragon-hall", "Artifact"),
        "player-0",
    );
    let attacker = test_instance(
        "temporary-attacker",
        test_definition("temporary-attacker", "Creature - Dwarf"),
        "player-0",
    );
    let hall_stack = StackObject {
        id: "stack:test-dragon-hall".to_string(),
        controller: "player-0".to_string(),
        card: hall_source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(hall_rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: "temporary-attacker".to_string(),
            },
        )]),
    };
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(attacker);
    engine
        .execute_effects(
            &hall_rule["effects"],
            &hall_stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the temporary trigger is granted");
    assert!(
        engine.state.players[0].battlefield[0]
            .definition
            .rules
            .iter()
            .any(|rule| rule["event"]["kind"] == "combatDamageToPlayer")
    );
    engine.enqueue_combat_damage_to_player_triggers("temporary-attacker", "player-1", 2);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the granted combat trigger resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| type_line_contains(&card.definition.type_line, "Treasure"))
    );
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup removes temporary granted abilities");
    assert!(
        !engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == "temporary-attacker")
            .expect("the attacker remains")
            .definition
            .rules
            .iter()
            .any(|rule| rule["event"]["kind"] == "combatDamageToPlayer")
    );

    let damaged = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Impenetrable Dragon".to_string(),
        type_line: "Legendary Creature - Dragon".to_string(),
        mana_cost: Some("{5}{R}".to_string()),
        oracle_text: Some(
            "Whenever Test Impenetrable Dragon is dealt noncombat damage, create that many Treasure tokens."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let damaged_rule = damaged.abilities[0]
        .rule
        .clone()
        .expect("the noncombat damage trigger parses");
    let mut dragon_definition =
        test_definition("test-impenetrable-dragon", "Legendary Creature - Dragon");
    dragon_definition.toughness = Some("10".to_string());
    dragon_definition.rules = vec![damaged_rule];
    engine.state.players[0].battlefield.push(test_instance(
        "test-impenetrable-dragon",
        dragon_definition,
        "player-0",
    ));
    engine
        .deal_damage_amount_with_kind(
            TargetRef::Permanent {
                instance_id: "test-impenetrable-dragon".to_string(),
            },
            2,
            "combat-source",
            true,
        )
        .expect("combat damage resolves without matching the trigger");
    assert!(engine.state.stack.is_empty());
    engine
        .deal_damage_amount_with_kind(
            TargetRef::Permanent {
                instance_id: "test-impenetrable-dragon".to_string(),
            },
            3,
            "noncombat-source",
            false,
        )
        .expect("noncombat damage creates the trigger");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the damage-count token trigger resolves");
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| type_line_contains(&card.definition.type_line, "Treasure"))
            .count(),
        4,
        "one Treasure came from the Hall and three from the damage amount"
    );
}

#[test]
fn life_loss_trigger_mills_the_triggering_player_by_the_actual_amount() {
    let mut engine = test_engine(2);
    let mut source_definition = test_definition("life-loss-observer", "Creature - Horror");
    source_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "lifeLost", "player": { "kind": "eachPlayer" } },
        "effects": [{
            "kind": "mill",
            "player": { "kind": "triggeringPlayer" },
            "count": { "kind": "decisionResult", "decisionId": "lifeLostAmount" },
        }],
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "life-loss-observer",
        source_definition,
        "player-0",
    ));
    engine.state.players[1].library = (0..6)
        .map(|index| {
            let id = format!("mill-target-{index}");
            test_instance(&id, test_definition(&id, "Basic Land - Island"), "player-1")
        })
        .collect();
    engine.state.players[1].graveyard.clear();

    engine
        .lose_life("player-1", 3, "test-source")
        .expect("the player loses life and creates the trigger");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the linked mill trigger resolves");

    assert_eq!(engine.state.players[1].life, 17);
    assert_eq!(engine.state.players[1].library.len(), 3);
    assert_eq!(engine.state.players[1].graveyard.len(), 3);
    assert_eq!(engine.state.players[0].graveyard.len(), 0);
}

#[test]
fn optional_sacrifice_binds_last_known_power_before_moving_the_card() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "counter-source",
        test_definition("counter-source", "Creature"),
        "player-0",
    );
    let mut sacrifice_definition = test_definition("large-sacrifice", "Creature");
    sacrifice_definition.power = Some("4".to_string());
    sacrifice_definition.toughness = Some("4".to_string());
    engine.state.players[0].battlefield.extend([
        source.clone(),
        test_instance("large-sacrifice", sacrifice_definition, "player-0"),
    ]);
    let stack_object = StackObject {
        id: "stack:linked-sacrifice".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };

    execute_effects_at_resolution_start(
        &mut engine,
        &json!([{
            "kind": "optionalAction",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "action": {
                "kind": "sacrificePermanents",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "count": { "kind": "integer", "value": 1 },
                "excludeSource": true,
                "bindPowerAs": "sacrificedPermanentPower",
            },
            "onPerformed": [{
                "kind": "putCounters",
                "permanent": { "kind": "self" },
                "counter": "+1/+1",
                "count": { "kind": "boundValue", "id": "sacrificedPermanentPower" },
            }],
        }]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the sacrifice and linked counters resolve");

    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "large-sacrifice")
    );
    let source = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "counter-source")
        .expect("the source remains on the battlefield");
    assert_eq!(source.counters.get("+1/+1"), Some(&4));
}

#[test]
fn dredge_replaces_each_draw_only_when_the_full_mill_is_possible() {
    struct ChooseDredge;
    impl DecisionProvider for ChooseDredge {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            request
                .options
                .iter()
                .position(|action| {
                    action
                        .decisions
                        .get("dredgeSource")
                        .and_then(Value::as_str)
                        .is_some()
                })
                .ok_or_else(|| EngineError::new("expected a legal dredge replacement"))
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    engine.state.players[0].graveyard.clear();
    engine.state.players[0].library = (0..4)
        .map(|index| {
            test_instance(
                &format!("library-{index}"),
                test_definition(&format!("library-{index}"), "Basic Land - Forest"),
                "player-0",
            )
        })
        .collect();
    let mut dredge_definition = test_definition("dredge-card", "Sorcery");
    dredge_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "dredge", "count": { "kind": "integer", "value": 3 } },
    }));
    engine.state.players[0].graveyard.push(test_instance(
        "dredge-card",
        dredge_definition.clone(),
        "player-0",
    ));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .draw_cards_with_replacements("player-0", 1, &mut ChooseDredge)
        .expect("a legal dredge replaces the draw");

    assert_eq!(engine.state.players[0].library.len(), 1);
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert_eq!(engine.state.players[0].hand[0].instance_id, "dredge-card");
    assert_eq!(engine.state.players[0].graveyard.len(), 3);
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "drawReplacedWithDredge"
            && event.card_instance_id.as_deref() == Some("dredge-card")
    }));
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardDrawn")
    );

    engine.state.players[0].hand.clear();
    engine.state.players[0].library = (0..2)
        .map(|index| {
            test_instance(
                &format!("short-library-{index}"),
                test_definition(&format!("short-library-{index}"), "Basic Land - Forest"),
                "player-0",
            )
        })
        .collect();
    engine.state.players[0].graveyard.clear();
    engine.state.players[0].graveyard.push(test_instance(
        "dredge-card-short",
        dredge_definition,
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .draw_cards_with_replacements("player-0", 1, &mut EmeritusDecisionProvider)
        .expect("an unavailable dredge falls back to the normal draw");
    assert_eq!(engine.state.players[0].library.len(), 1);
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert_eq!(
        engine.state.players[0].graveyard[0].instance_id,
        "dredge-card-short"
    );
}

#[test]
fn saga_chapter_can_permanently_grant_a_canonical_mana_ability() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.clear();
    let granted_ability = json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "mana": { "kind": "fixedMana", "symbol": "C", "amount": { "kind": "integer", "value": 1 } },
        }],
    });
    let mut saga_definition = test_definition("granting-saga", "Enchantment - Saga");
    saga_definition.rules.push(json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "sagaChapterReached",
            "object": { "kind": "self" },
            "chapters": [{ "kind": "integer", "value": 1 }],
        },
        "effects": [{
            "kind": "grantAbility",
            "object": { "kind": "self" },
            "ability": granted_ability,
            "duration": { "kind": "permanent" },
        }],
    }));
    let saga = test_instance("granting-saga", saga_definition, "player-0");
    engine.state.players[0].battlefield.push(saga.clone());

    engine.enqueue_saga_chapter_triggers(&saga, 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the Saga chapter resolves");

    assert!(
        engine.state.players[0].battlefield[0]
            .definition
            .rules
            .iter()
            .any(|rule| value_kind(rule) == Some("manaAbility"))
    );
}

#[test]
fn saga_is_sacrificed_only_after_its_final_chapter_ability_leaves_the_stack() {
    let mut saga_definition = test_definition("completed-saga", "Enchantment - Saga");
    let final_chapter_rule = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "sagaChapterReached",
            "object": { "kind": "self" },
            "chapters": [{ "kind": "integer", "value": 3 }],
        },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "abilityController" },
            "amount": { "kind": "integer", "value": 1 },
        }],
    });
    saga_definition.rules = vec![final_chapter_rule.clone()];

    let mut saga = test_instance("completed-saga", saga_definition, "player-0");
    saga.counters.insert("lore".to_string(), 3);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![saga.clone()];
    engine.state.stack.push(StackObject {
        id: "stack:completed-saga:chapter-three".to_string(),
        controller: "player-0".to_string(),
        card: saga,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(final_chapter_rule),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });

    engine.check_state_based_actions();
    assert!(engine.permanent_position("completed-saga").is_some());

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the final Saga chapter resolves");

    assert!(engine.permanent_position("completed-saga").is_none());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "completed-saga")
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "permanentToGraveyard"
            && event.card_instance_id.as_deref() == Some("completed-saga")
            && event.detail["reason"] == "sacrificed"
    }));
}

#[test]
fn parsed_multi_chapter_saga_adds_fixed_mana_when_each_chapter_resolves() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Burn, Burn, Tree and Fern".to_string(),
        type_line: "Enchantment - Saga".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some("III, IV â€” Add {R}.".to_string()),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the fixed-mana Saga chapter parses");
    assert!(rule_is_executable(&rule));

    let mut definition = test_definition("burn-burn-tree-and-fern", "Enchantment - Saga");
    definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.clear();
    let saga = test_instance("burn-burn-tree-and-fern", definition, "player-0");
    engine.state.players[0].battlefield.push(saga.clone());

    engine.enqueue_saga_chapter_triggers(&saga, 3);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("chapter III resolves");
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    assert_eq!(engine.state.players[0].mana_pool[0].symbol, "R");

    engine.enqueue_saga_chapter_triggers(&saga, 4);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("chapter IV resolves");
    assert_eq!(engine.state.players[0].mana_pool.len(), 2);
    assert!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .all(|mana| mana.symbol == "R")
    );
}

#[test]
fn parsed_restricted_color_combination_mana_retains_its_spending_filter() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Desolation of Smaug".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{3}{R}".to_string()),
        oracle_text: Some(
            "Add four mana in any combination of colors. Spend this mana only to cast Dragon spells."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the restricted mana spell parses");
    assert!(rule_is_executable(&rule));
    let effect = rule["effects"][0].clone();
    let source = test_instance(
        "desolation-of-smaug",
        test_definition("desolation-of-smaug", "Sorcery"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:desolation-of-smaug".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut engine = test_engine(2);
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the restricted mana effect executes");

    assert_eq!(engine.state.players[0].mana_pool.len(), 4);
    assert!(engine.state.players[0].mana_pool.iter().all(|mana| {
        mana.spend_restriction.as_ref().is_some_and(|restriction| {
            restriction["kind"] == "castSpell"
                && restriction["where"]["kind"] == "subtypeContains"
                && restriction["where"]["value"] == "Dragon"
        })
    }));
}

#[test]
fn multi_kicker_declarations_cover_every_subset_and_charge_only_selected_costs() {
    let engine = test_engine(2);
    let mut definition = test_definition("multi-kicker", "Creature - Test");
    definition.mana_cost = "{2}".to_string();
    definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "kicker",
            "costs": [
                { "kind": "payMana", "manaCost": "{G}" },
                { "kind": "payMana", "manaCost": "{1}{U}" },
            ],
            "repeatable": false,
        },
    }));

    let declarations = engine
        .declarations_for_card(&definition, "player-0")
        .expect("multi-kicker produces declarations");
    assert_eq!(declarations.len(), 4);
    let both = declarations
        .iter()
        .find(|declaration| {
            declaration.decisions["kickerPaid:{G}"] == true
                && declaration.decisions["kickerPaid:{1}{U}"] == true
        })
        .expect("the both-kickers subset exists");
    assert_eq!(
        engine.casting_additional_mana_costs(&definition, "player-0", &both.decisions,),
        vec!["{G}".to_string(), "{1}{U}".to_string()]
    );
    assert!(engine.condition_value(
        &json!({
            "kind": "kickerCostWasPaid",
            "spell": { "kind": "self" },
            "cost": "{1}{U}",
        }),
        "player-0",
        &both.decisions,
    ));
}

#[test]
fn escalate_repeats_the_shared_cost_for_each_extra_selected_mode() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand = (1..=3)
        .map(|index| {
            test_instance(
                &format!("escalate-payment-{index}"),
                test_definition(&format!("escalate-payment-{index}"), "Creature - Test"),
                "player-0",
            )
        })
        .collect();
    let mut definition = test_definition("escalate-spell", "Sorcery");
    definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "escalate",
                "cost": { "kind": "discardCard", "where": null },
            },
        }),
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": [{
                    "id": "chosenModes",
                    "kind": "chooseModes",
                    "minimum": 1,
                    "maximum": 3,
                    "options": ["mode1", "mode2", "mode3"],
                }],
            },
            "effects": [],
        }),
    ];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_card(&definition, "player-0")
        .expect("escalate declarations are generated");
    let one_mode = declarations
        .iter()
        .find(|declaration| escalate_payment_count(&declaration.decisions) == 0)
        .expect("choosing one mode remains free");
    assert!(GameEngine::escalate_cost_target_ids(&definition, &one_mode.decisions).is_empty());

    let three_modes = declarations
        .iter()
        .find(|declaration| {
            escalate_payment_count(&declaration.decisions) == 2
                && GameEngine::escalate_cost_target_ids(&definition, &declaration.decisions)
                    .iter()
                    .all(|target_id| declaration.targets.contains_key(target_id))
        })
        .expect("choosing three modes declares two payments")
        .clone();
    let payment_targets = GameEngine::escalate_cost_target_ids(&definition, &three_modes.decisions)
        .into_iter()
        .map(|target_id| three_modes.targets[&target_id].clone())
        .collect::<Vec<_>>();
    assert_eq!(payment_targets.len(), 2);
    assert_ne!(payment_targets[0], payment_targets[1]);

    let action = LegalAction {
        id: "cast:escalate-spell".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast escalate spell".to_string(),
        card_instance_id: Some("escalate-spell".to_string()),
        payment_sources: Vec::new(),
        decisions: three_modes.decisions,
        targets: three_modes.targets,
        target_order: three_modes.target_order,
        attacker_id: None,
        blocker_id: None,
    };
    engine
        .apply_escalate_costs(&action, &definition)
        .expect("both escalate discard costs are paid");
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
}

#[test]
fn repeatable_modal_declarations_generate_multisets_and_count_occurrences() {
    let engine = test_engine(2);
    let mut definition = test_definition("repeatable-modal", "Instant");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "chosenModes",
                "kind": "chooseModes",
                "minimum": 3,
                "maximum": 3,
                "options": ["mode1", "mode2", "mode3"],
                "allowRepeated": true,
            }],
        },
        "effects": [],
    })];

    let declarations = engine
        .declarations_for_card(&definition, "player-0")
        .expect("repeatable modes generate declarations");
    assert_eq!(declarations.len(), 10);
    let repeated = declarations
        .iter()
        .find(|declaration| {
            declaration.decisions["chosenModes"] == json!(["mode1", "mode1", "mode1"])
        })
        .expect("the same mode can be selected three times");
    assert!(engine.condition_value(
        &json!({
            "kind": "selectionCountAtLeast",
            "selection": { "kind": "decisionResult", "decisionId": "chosenModes" },
            "value": "mode1",
            "minimum": { "kind": "integer", "value": 3 },
        }),
        "player-0",
        &repeated.decisions,
    ));
}

#[test]
fn eligible_companion_can_move_from_sideboard_to_hand_once_at_sorcery_timing() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].mana_pool = (0..3)
        .map(|_| FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        })
        .collect();
    let mut companion_definition = test_definition("test-companion", "Creature - Bird");
    companion_definition.is_sideboard = true;
    companion_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "companion",
            "deckCondition": {
                "kind": "minimumDeckSizeExtra",
                "count": { "kind": "integer", "value": 20 },
            },
            "acquisitionCost": { "kind": "payMana", "manaCost": "{3}" },
            "timing": { "kind": "sorceryTiming" },
        },
    }));
    let mut companion = test_instance("test-companion", companion_definition, "player-0");
    companion
        .flags
        .insert("companionEligible".to_string(), true);
    engine.state.players[0].sideboard.push(companion);

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.decisions["companionToHand"].as_bool() == Some(true)
                && action.card_instance_id.as_deref() == Some("test-companion")
        })
        .expect("eligible companion action is legal");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("companion payment and move resolve");
    assert!(engine.state.players[0].sideboard.is_empty());
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "test-companion")
    );
    assert!(!engine.legal_priority_actions(0).iter().any(|action| {
        action
            .decisions
            .get("companionToHand")
            .and_then(Value::as_bool)
            == Some(true)
    }));
}

#[test]
fn parsed_companion_condition_reads_every_scoped_starting_deck_card() {
    // CR 702.139a-b: Lurrus's condition is composed from the shared card
    // query (`permanent card`) and possession comparison (`mana value 2 or
    // less`); nonpermanent cards are outside its scope.
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Lurrus of the Dream-Den".to_string(),
        type_line: "Legendary Creature - Cat Nightmare".to_string(),
        mana_cost: Some("{1}{W/B}{W/B}".to_string()),
        oracle_text: Some(
            "Companion \u{2014} Each permanent card in your starting deck has mana value 2 or less. (If this card is your chosen companion, you may put it into your hand from outside the game for {3} as a sorcery.)"
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let mut lurrus = test_definition("lurrus", "Legendary Creature - Cat Nightmare");
    lurrus.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    let ability = companion_ability(&lurrus).expect("parsed companion is supported");
    let card = |id: &str, type_line: &str, cost: &str| {
        let mut definition = test_definition(id, type_line);
        definition.mana_cost = cost.to_string();
        definition
    };
    let mut deck = vec![
        card("bear", "Creature - Bear", "{1}{G}"),
        card("forest", "Basic Land - Forest", ""),
        card("big-instant", "Instant", "{4}{U}"),
    ];
    assert!(companion_deck_condition_met(
        ability,
        deck.len(),
        GameMode::Legacy,
        &deck
    ));
    deck.push(card("big-enchantment", "Enchantment", "{2}{W}"));
    assert!(!companion_deck_condition_met(
        ability,
        deck.len(),
        GameMode::Legacy,
        &deck
    ));
}

#[test]
fn nonmana_flashback_cost_is_declared_and_paid_compositionally() {
    let mut engine = test_engine(2);
    let creature = test_instance(
        "flashback-sacrifice",
        test_definition("flashback-sacrifice", "Creature - Test"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(creature);

    let cost = json!({
        "kind": "sacrificePermanent",
        "where": { "kind": "cardTypeContains", "value": "Creature" },
    });
    let declarations = engine
        .declarations_for_keyword_cost(
            vec![CastingDeclaration {
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
            }],
            &cost,
            "player-0",
            "flashbackCost",
        )
        .expect("supported keyword cost produces declarations");
    assert_eq!(declarations.len(), 1);
    assert_eq!(
        declarations[0].targets["flashbackCost"],
        TargetRef::Permanent {
            instance_id: "flashback-sacrifice".to_string(),
        }
    );

    let mut spell = test_definition("flashback-spell", "Sorcery");
    spell.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "flashback", "cost": cost },
    }));
    let action = LegalAction {
        id: "cast:flashback-spell".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast flashback spell".to_string(),
        card_instance_id: Some("flashback-spell".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([("useFlashback".to_string(), Value::Bool(true))]),
        targets: declarations[0].targets.clone(),
        target_order: declarations[0].target_order.clone(),
        attacker_id: None,
        blocker_id: None,
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_flashback_cost(&action, &spell, &mut EmeritusDecisionProvider)
        .expect("flashback sacrifice cost is payable");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "flashback-sacrifice")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "flashback-sacrifice")
    );
}

#[test]
fn splice_adds_effects_to_the_receiving_spell_and_keeps_its_card_in_hand() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand.clear();

    let mut receiving = test_definition("receiving-arcane", "Instant - Arcane");
    receiving.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [] },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    }));
    let receiving = test_instance("receiving-arcane", receiving, "player-0");

    let mut splice = test_definition("splice-source", "Instant - Arcane");
    splice.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [] },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 3 },
        }],
    }));
    splice.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "splice",
            "onto": { "kind": "subtypeContains", "value": "Arcane" },
            "cost": { "kind": "payMana", "manaCost": "{0}" },
        },
    }));
    let splice = test_instance("splice-source", splice, "player-0");
    engine.state.players[0].hand.extend([receiving, splice]);

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("receiving-arcane")
                && action
                    .decisions
                    .get("splicedCards")
                    .and_then(Value::as_array)
                    .is_some_and(|cards| cards.iter().any(|card| card == "splice-source"))
        })
        .expect("the Arcane spell has a legal spliced casting declaration");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spliced spell can be cast");

    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "splice-source")
    );
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .expect("spell is on the stack")
            .card
            .definition
            .rules
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .count(),
        2
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("both the printed and spliced effects resolve");
    assert_eq!(engine.state.players[0].life, 24);
    let resolved = engine.state.players[0]
        .graveyard
        .iter()
        .find(|card| card.instance_id == "receiving-arcane")
        .expect("the receiving instant moves to the graveyard");
    assert_eq!(
        resolved
            .definition
            .rules
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .count(),
        1,
        "temporary splice rules must not remain on the physical card"
    );
}

#[test]
fn escape_selects_an_aggregate_card_type_cost_and_casts_from_the_graveyard() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand.clear();
    engine.state.players[0].graveyard.clear();
    engine.state.players[0].mana_pool = ["C", "C", "B"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();

    let mut escaping_definition = test_definition("escaping-creature", "Creature - Test");
    escaping_definition.mana_cost = "{6}{B}".to_string();
    escaping_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "escape",
            "costs": [
                { "kind": "payMana", "manaCost": "{2}{B}" },
                {
                    "kind": "exileGraveyardCards",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "where": null,
                    "excludeSource": true,
                    "quantity": { "kind": "anyNumber" },
                    "aggregateCondition": {
                        "kind": "distinctCardTypesAtLeast",
                        "count": { "kind": "integer", "value": 4 },
                    },
                    "decisionId": "escapeExileCards",
                },
            ],
        },
    }));
    engine.state.players[0].graveyard.extend([
        test_instance("escaping-creature", escaping_definition, "player-0"),
        test_instance(
            "artifact-creature",
            test_definition("artifact-creature", "Artifact Creature - Construct"),
            "player-0",
        ),
        test_instance(
            "instant-card",
            test_definition("instant-card", "Instant"),
            "player-0",
        ),
        test_instance(
            "land-card",
            test_definition("land-card", "Land"),
            "player-0",
        ),
    ]);

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("escaping-creature")
                && action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
                && action
                    .decisions
                    .get("escapeExileCardsDeferred")
                    .and_then(Value::as_bool)
                    == Some(true)
        })
        .expect("four card types produce a legal escape declaration");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("escape casts the creature and exiles its selected payment cards");
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(engine.state.players[0].exile.len(), 3);
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .map(|object| object.card.instance_id.as_str()),
        Some("escaping-creature")
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("escaped creature resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "escaping-creature")
    );
}

#[test]
fn impending_uses_an_alternative_cost_and_removes_creature_type_until_time_expires() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand.clear();
    engine.state.players[0].mana_pool = ["C", "B"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    let mut definition = test_definition("impending-card", "Enchantment Creature - Avatar");
    definition.mana_cost = "{5}{B}{B}".to_string();
    definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "impending",
            "timeCounters": { "kind": "integer", "value": 2 },
            "cost": { "kind": "payMana", "manaCost": "{1}{B}" },
        },
    }));
    engine.state.players[0]
        .hand
        .push(test_instance("impending-card", definition, "player-0"));

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("impending-card")
                && action
                    .decisions
                    .get("useImpending")
                    .and_then(Value::as_bool)
                    == Some(true)
        })
        .expect("the impending alternative cast is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the impending spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the impending permanent resolves");
    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "impending-card")
        .expect("the permanent entered");
    assert_eq!(permanent.counters.get("time"), Some(&2));
    assert!(!engine.permanent_is_creature(permanent));

    engine.enqueue_step_triggers("endStep");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the first impending end-step trigger resolves");
    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "impending-card")
        .expect("the permanent remains");
    assert_eq!(permanent.counters.get("time"), Some(&1));
    assert!(!engine.permanent_is_creature(permanent));

    engine.enqueue_step_triggers("endStep");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the final impending end-step trigger resolves");
    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "impending-card")
        .expect("the permanent remains after impending");
    assert_eq!(permanent.counters.get("time"), Some(&0));
    assert!(engine.permanent_is_creature(permanent));
}

#[test]
fn graveyard_destination_replacement_applies_from_any_zone_without_death_triggers() {
    let mut engine = test_engine(2);
    let mut leyline = test_definition("graveyard-replacement", "Enchantment");
    leyline.rules.push(json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "replaceGraveyardDestination",
            "graveyardOwners": {
                "kind": "opponentsOf",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
            "from": { "kind": "anyZone" },
            "to": { "kind": "exile" },
        }],
    }));
    engine.state.players[0].battlefield.push(test_instance(
        "graveyard-replacement",
        leyline,
        "player-0",
    ));
    engine.state.players[1].battlefield.push(test_instance(
        "opponent-creature",
        test_definition("opponent-creature", "Creature - Test"),
        "player-1",
    ));
    engine.state.players[1].library.clear();
    engine.state.players[1].library.push(test_instance(
        "opponent-library-card",
        test_definition("opponent-library-card", "Instant"),
        "player-1",
    ));
    engine.state.players[0].library.clear();
    engine.state.players[0].library.push(test_instance(
        "controller-library-card",
        test_definition("controller-library-card", "Instant"),
        "player-0",
    ));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("opponent-creature", "destroyed")
        .expect("the opponent permanent changes zones");
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == "opponent-creature")
    );
    assert!(!engine.state.events.iter().any(|event| {
        event.kind == "permanentDied"
            && event.card_instance_id.as_deref() == Some("opponent-creature")
    }));

    engine
        .mill_cards("player-1", 1, Some("player-0"))
        .expect("the opponent can still mill a replaced card");
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == "opponent-library-card")
    );
    assert!(engine.state.players[1].graveyard.is_empty());

    engine
        .mill_cards("player-0", 1, Some("player-0"))
        .expect("the replacement does not affect its controller");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "controller-library-card")
    );
}

#[test]
fn stacked_mill_multipliers_apply_to_opponents_only() {
    let mut engine = test_engine(2);
    let mut bruvac = test_definition("bruvac", "Legendary Creature - Human Advisor");
    bruvac.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "multiplyMill",
            "players": {
                "kind": "opponentsOf",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
            "factor": { "kind": "integer", "value": 2 },
        }],
    })];
    engine.state.players[0].battlefield = (0..4)
        .map(|index| test_instance(&format!("bruvac-{index}"), bruvac.clone(), "player-0"))
        .collect();
    engine.state.players[1].library = (0..20)
        .map(|index| {
            let id = format!("opponent-library-{index}");
            test_instance(&id, test_definition(&id, "Instant"), "player-1")
        })
        .collect();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .mill_cards("player-1", 1, Some("player-0"))
        .expect("four Bruvacs multiply one mill event by sixteen");
    assert_eq!(engine.state.players[1].graveyard.len(), 16);
    assert_eq!(engine.state.players[1].library.len(), 4);

    let controller_library_before = engine.state.players[0].library.len();
    engine
        .mill_cards("player-0", 1, Some("player-0"))
        .expect("Bruvac does not multiply its controller's mill");
    assert_eq!(
        engine.state.players[0].library.len(),
        controller_library_before - 1
    );
}

#[test]
fn profane_memento_triggers_once_for_each_matching_milled_card() {
    let mut engine = test_engine(2);
    let mut memento = test_definition("profane-memento", "Artifact");
    memento.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "opponentCardEnteredGraveyard",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "abilityController" },
            "amount": { "kind": "integer", "value": 1 },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("profane-memento", memento, "player-0")];
    engine.state.players[1].library = vec![
        test_instance(
            "milled-creature-a",
            test_definition("milled-creature-a", "Creature - Beast"),
            "player-1",
        ),
        test_instance(
            "milled-instant",
            test_definition("milled-instant", "Instant"),
            "player-1",
        ),
        test_instance(
            "milled-creature-b",
            test_definition("milled-creature-b", "Artifact Creature - Robot"),
            "player-1",
        ),
    ];
    let life_before = engine.state.players[0].life;

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .mill_cards("player-1", 3, Some("player-0"))
        .expect("the three cards are milled");
    assert_eq!(engine.state.stack.len(), 2);
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("each Profane Memento trigger resolves");
    }
    assert_eq!(engine.state.players[0].life, life_before + 2);
}

#[test]
fn linked_exiled_creatures_return_with_entering_characteristics() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "ghost-vacuum",
        test_definition("ghost-vacuum", "Artifact"),
        "player-0",
    );
    let creature = test_instance(
        "vacuumed-creature",
        test_definition("vacuumed-creature", "Creature - Beast"),
        "player-1",
    );
    let instant = test_instance(
        "vacuumed-instant",
        test_definition("vacuumed-instant", "Instant"),
        "player-1",
    );
    engine.state.players[1].exile = vec![creature, instant];
    for card_id in ["vacuumed-creature", "vacuumed-instant"] {
        engine.state.rule_modifiers.push(json!({
            "kind": "exiledWithSource",
            "sourceCardInstanceId": "ghost-vacuum",
            "cardInstanceId": card_id,
        }));
    }
    let stack_object = StackObject {
        id: "stack:ghost-vacuum".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "moveCards",
        "cards": {
            "kind": "filterObjects",
            "objects": { "kind": "cardsExiledWithSource" },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        },
        "to": {
            "kind": "battlefield",
            "player": { "kind": "abilityController" },
            "tapped": false,
            "enterWithCounters": [{
                "counter": "flying",
                "count": { "kind": "integer", "value": 1 },
            }],
            "addTypes": ["Creature"],
            "addSubtypes": ["Spirit"],
            "basePower": { "kind": "integer", "value": 1 },
            "baseToughness": { "kind": "integer", "value": 1 },
            "retainExistingTypes": true,
        },
    });

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the linked creature return resolves");

    let returned = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "vacuumed-creature")
        .expect("the linked creature returns under the ability controller's control");
    assert_eq!(returned.controller, "player-0");
    assert_eq!(returned.definition.power.as_deref(), Some("1"));
    assert_eq!(returned.definition.toughness.as_deref(), Some("1"));
    assert!(type_line_contains(&returned.definition.type_line, "Spirit"));
    assert_eq!(returned.counters.get("flying"), Some(&1));
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == "vacuumed-instant")
    );
}

#[test]
fn high_tide_adds_blue_mana_only_to_tapped_islands() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        mana_source("island", "Basic Land - Island", "{U}", None),
        mana_source("wastes", "Basic Land - Wastes", "{C}", None),
    ];
    let stack_object = StackObject {
        id: "stack:high-tide".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "high-tide",
            test_definition("high-tide", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effect(
            &json!({
                "kind": "installAdditionalManaOnLandTap",
                "where": { "kind": "subtypeContains", "value": "Island" },
                "mana": "U",
                "duration": { "kind": "untilEndOfCurrentTurn" },
            }),
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("High Tide installs its temporary mana modifier");

    let island_action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("island"))
        .expect("the Island has a mana action");
    engine
        .apply_priority_action(&island_action, &mut EmeritusDecisionProvider)
        .expect("the Island mana ability resolves");
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["U", "U"]
    );

    let wastes_action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("wastes"))
        .expect("Wastes has a mana action");
    engine
        .apply_priority_action(&wastes_action, &mut EmeritusDecisionProvider)
        .expect("the non-Island mana ability resolves");
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["U", "U", "C"]
    );
}

#[test]
fn trap_alternative_cost_conditions_use_turn_history() {
    let mut engine = test_engine(2);
    // One opponent had three or more cards put into their graveyard: the
    // greatest per-opponent sum of the generic event history.
    let ravenous_condition = json!({
        "kind": "compare",
        "operator": ">=",
        "left": {
            "kind": "countEventsThisTurn",
            "event": "cardsEnteredGraveyard",
            "player": {
                "kind": "opponentsOf",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
            "measure": "cards",
            "aggregate": "greatestPerPlayer",
        },
        "right": { "kind": "integer", "value": 3 },
    });
    assert!(condition_supported(&ravenous_condition));
    engine.record_event(
        "cardsEnteredGraveyard",
        Some("player-1".to_string()),
        None,
        json!({ "cardIds": ["grave-a", "grave-b"] }),
    );
    assert!(!engine.condition_value(&ravenous_condition, "player-0", &BTreeMap::new()));
    engine.record_event(
        "cardsEnteredGraveyard",
        Some("player-1".to_string()),
        None,
        json!({ "cardIds": ["grave-c"] }),
    );
    assert!(engine.condition_value(&ravenous_condition, "player-0", &BTreeMap::new()));

    let countered_creature = test_instance(
        "countered-creature",
        test_definition("countered-creature", "Creature - Beast"),
        "player-0",
    );
    engine.state.players[0].graveyard.push(countered_creature);
    // A creature spell of the controller countered by an opponent's object:
    // the countered spell's record names the counter source's controller.
    let summoning_condition = json!({
        "kind": "compare",
        "operator": ">=",
        "left": {
            "kind": "countEventsThisTurn",
            "event": "spellCountered",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "detail": { "objectKind": "spell" },
            "relatedPlayers": {
                "counterSourceControllerId": {
                    "kind": "opponentsOf",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
        },
        "right": { "kind": "integer", "value": 1 },
    });
    assert!(condition_supported(&summoning_condition));
    engine.record_event(
        "spellCountered",
        Some("player-0".to_string()),
        Some("countered-creature".to_string()),
        json!({
            "objectKind": "spell",
            "counterSourceControllerId": "player-1",
        }),
    );
    assert!(engine.condition_value(&summoning_condition, "player-0", &BTreeMap::new()));
    assert!(!engine.condition_value(&summoning_condition, "player-1", &BTreeMap::new()));
}

#[test]
fn superior_spider_man_copies_and_exiles_a_graveyard_creature() {
    let mut engine = test_engine(2);
    let copied = test_instance(
        "graveyard-wizard",
        test_definition("Graveyard Wizard", "Creature - Wizard"),
        "player-1",
    );
    engine.state.players[1].graveyard.push(copied);
    let mut entering_definition = test_definition(
        "Superior Spider-Man",
        "Legendary Creature - Spider Human Hero",
    );
    entering_definition.rules = vec![json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "decisions": [{
            "id": "graveyardEntryCopy",
            "kind": "chooseGraveyardCard",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "optional": true,
        }],
        "replacement": [{
            "kind": "copyEnteringGraveyardCard",
            "decisionId": "graveyardEntryCopy",
            "name": "Superior Spider-Man",
            "basePower": { "kind": "integer", "value": 4 },
            "baseToughness": { "kind": "integer", "value": 4 },
            "addTypes": ["Spider", "Human", "Hero"],
            "exileChosenCard": true,
        }],
    })];
    let mut entering = test_instance("superior-spider-man", entering_definition, "player-0");
    let decisions = BTreeMap::from([(
        "graveyardEntryCopy".to_string(),
        json!(["graveyard-wizard"]),
    )]);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_enter_replacements_with_decisions(
            &mut entering,
            &mut EmeritusDecisionProvider,
            &decisions,
        )
        .expect("Superior Spider-Man's entry replacement resolves");

    assert_eq!(entering.definition.name, "Superior Spider-Man");
    assert_eq!(entering.definition.power.as_deref(), Some("4"));
    assert_eq!(entering.definition.toughness.as_deref(), Some("4"));
    for subtype in ["Wizard", "Spider", "Human", "Hero"] {
        assert!(type_line_contains(&entering.definition.type_line, subtype));
    }
    assert!(engine.state.players[1].graveyard.is_empty());
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == "graveyard-wizard")
    );
}

#[test]
fn zone_enchant_reanimates_its_linked_card_and_sacrifices_it_when_the_aura_leaves() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand.clear();
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "B".to_string(),
        spend_restriction: None,
    }];

    let old_enchant_rule = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "enchant",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "zone": { "kind": "anyGraveyard" },
        },
    });
    let new_enchant_rule = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "enchant",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "linkedToSource": true,
        },
    });
    let mut aura_definition = test_definition("zone-aura", "Enchantment - Aura");
    aura_definition.mana_cost = "{B}".to_string();
    aura_definition.rules.push(old_enchant_rule.clone());
    aura_definition.rules.push(json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "condition": { "kind": "sourceOnBattlefield" },
        "effects": [
            {
                "kind": "replaceAbility",
                "object": { "kind": "self" },
                "from": old_enchant_rule,
                "to": new_enchant_rule,
                "duration": { "kind": "permanent" },
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "attachedObject", "attachment": { "kind": "self" } },
                "to": {
                    "kind": "battlefield",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "tapped": false,
                },
                "linkToSource": true,
            },
            {
                "kind": "grantAbility",
                "object": { "kind": "self" },
                "duration": { "kind": "permanent" },
                "ability": {
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "permanentLeftBattlefield", "object": { "kind": "self" } },
                    "effects": [{
                        "kind": "sacrificePermanent",
                        "permanent": {
                            "kind": "attachedPermanent",
                            "attachment": { "kind": "self" },
                        },
                    }],
                },
            },
        ],
    }));
    engine.state.players[0]
        .hand
        .push(test_instance("zone-aura", aura_definition, "player-0"));
    engine.state.players[1].graveyard.push(test_instance(
        "linked-creature",
        test_definition("linked-creature", "Creature - Test"),
        "player-1",
    ));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("zone-aura")
                && matches!(
                    action.targets.get("enchantTarget"),
                    Some(TargetRef::Card { instance_id }) if instance_id == "linked-creature"
                )
        })
        .expect("the Aura can target a creature card in either graveyard");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("the zone-targeting Aura is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the Aura enters attached to the linked graveyard card");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the Aura entry trigger reanimates the linked card");

    let aura = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "zone-aura")
        .expect("the Aura remains on the battlefield");
    assert_eq!(aura.attached_to.as_deref(), Some("linked-creature"));
    let creature = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "linked-creature")
        .expect("the linked creature moved to the Aura controller's battlefield");
    assert_eq!(creature.controller, "player-0");

    engine
        .move_permanent_to_graveyard("zone-aura", "destroyed")
        .expect("the Aura leaves the battlefield");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the granted leave trigger resolves");
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "linked-creature")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "linked-creature")
    );
}

#[test]
fn linked_exile_grants_activated_abilities_and_flexible_activation_mana() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);

    let mut source_definition = test_definition("ability-source", "Artifact");
    source_definition.rules.push(json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "spendManaAsAnyColorForActivatedAbilities",
            "objects": {
                "kind": "permanents",
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
        }],
    }));
    source_definition.rules.push(json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "grantActivatedAbilitiesFromLinkedExile",
            "objects": {
                "kind": "permanents",
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": {
                    "kind": "and",
                    "operands": [
                        { "kind": "cardTypeContains", "value": "Creature" },
                        { "kind": "hasCounter", "counter": "+1/+1" },
                    ],
                },
            },
            "cards": {
                "kind": "cards",
                "zone": { "kind": "exile", "player": { "kind": "eachPlayer" } },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "linkedSource": { "kind": "self" },
            },
        }],
    }));
    engine.state.players[0].battlefield.push(test_instance(
        "ability-source",
        source_definition,
        "player-0",
    ));

    let mut recipient = test_instance(
        "ability-recipient",
        test_definition("ability-recipient", "Creature - Test"),
        "player-0",
    );
    recipient.counters.insert("+1/+1".to_string(), 1);
    engine.state.players[0].battlefield.push(recipient);
    engine.state.players[0].battlefield.push(test_instance(
        "red-mana-source",
        test_definition("red-mana-source", "Basic Land - Mountain"),
        "player-0",
    ));

    let mut exiled_definition = test_definition("exiled-creature", "Creature - Test");
    exiled_definition.rules.push(json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "payMana", "manaCost": "{U}" }],
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 2 },
        }],
    }));
    engine.state.players[0].exile.push(test_instance(
        "exiled-creature",
        exiled_definition,
        "player-0",
    ));
    engine.state.rule_modifiers.push(json!({
        "kind": "exiledWithSource",
        "sourceCardInstanceId": "ability-source",
        "cardInstanceId": "exiled-creature",
    }));

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("ability-recipient")
                && action.decisions.contains_key("grantedAbilityRule")
        })
        .expect("the linked exiled creature grants its activation");
    assert!(
        action
            .payment_sources
            .iter()
            .any(|source| source == "red-mana-source")
    );
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("red mana pays the granted blue activation cost");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the granted ability resolves");
    assert_eq!(engine.state.players[0].life, 22);

    engine.state.players[0]
        .battlefield
        .iter_mut()
        .find(|card| card.instance_id == "ability-recipient")
        .expect("recipient remains")
        .counters
        .remove("+1/+1");
    assert!(!engine.legal_priority_actions(0).iter().any(|action| {
        action.card_instance_id.as_deref() == Some("ability-recipient")
            && action.decisions.contains_key("grantedAbilityRule")
    }));
}

#[test]
fn energy_cascade_exiles_to_nonland_and_casts_by_mana_value() {
    struct CastRevealedCard;
    impl DecisionProvider for CastRevealedCard {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Ok(request
                .options
                .iter()
                .position(|action| action.kind == ActionKind::CastSpell)
                .unwrap_or(0))
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].library.clear();
    engine.state.players[0].counters.remove("energy");

    let mut revealed_definition = test_definition("revealed-spell", "Instant");
    revealed_definition.mana_cost = "{1}{U}".to_string();
    revealed_definition.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [] },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    }));
    engine.state.players[0].library.push(test_instance(
        "revealed-spell",
        revealed_definition,
        "player-0",
    ));
    engine.state.players[0].library.push(test_instance(
        "revealed-land",
        test_definition("revealed-land", "Basic Land - Forest"),
        "player-0",
    ));

    let trigger_rule = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [
            {
                "kind": "addPlayerCounters",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "counter": "energy",
                "count": { "kind": "integer", "value": 2 },
            },
            {
                "kind": "conditionalEffect",
                "condition": { "kind": "wasCastFromHand", "object": { "kind": "self" } },
                "then": [
                    {
                        "kind": "exileFromTopUntil",
                        "zone": {
                            "kind": "library",
                            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        },
                        "bind": "exiledCards",
                        "faceDown": false,
                        "stopWhere": {
                            "kind": "not",
                            "operand": { "kind": "cardTypeContains", "value": "Land" },
                        },
                        "alsoStopsWhen": { "kind": "sourceZoneEmpty" },
                    },
                    {
                        "kind": "castAnyNumber",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "cards": { "kind": "boundObjects", "binding": "exiledCards" },
                        "where": { "kind": "canBeCastAsSpell" },
                        "timing": { "kind": "duringResolution" },
                        "withoutPayingManaCost": false,
                        "alternativeCost": {
                            "kind": "payPlayerCounters",
                            "counter": "energy",
                            "count": { "kind": "manaValueOfCastCard" },
                        },
                        "alternativeCostsAllowed": false,
                        "additionalCostsApply": true,
                        "variableManaValue": 0,
                        "maximum": { "kind": "integer", "value": 1 },
                    },
                ],
                "else": [],
            },
        ],
    });
    assert!(triggered_rule_supported(&trigger_rule));
    let mut source = test_instance(
        "energy-source",
        test_definition("energy-source", "Creature - Dinosaur"),
        "player-0",
    );
    source.flags.insert("wasCastFromHand".to_string(), true);
    engine.state.stack.push(StackObject {
        id: "energy-trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(trigger_rule),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut CastRevealedCard)
        .expect("the energy cascade trigger resolves");
    assert!(engine.state.players[0].library.is_empty());
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "revealed-land")
    );
    assert_eq!(
        engine.state.players[0]
            .counters
            .get("energy")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .map(|object| object.card.instance_id.as_str()),
        Some("revealed-spell")
    );
    engine
        .resolve_top_stack(&mut CastRevealedCard)
        .expect("the energy-cast spell resolves");
    assert_eq!(engine.state.players[0].life, 21);
}

#[test]
fn split_second_leaves_only_mana_abilities_and_pass_priority() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let mut mana_source_definition = test_definition("mana-source", "Artifact");
    mana_source_definition.rules.push(json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "mana": {
                "kind": "fixedMana",
                "symbol": "C",
                "amount": { "kind": "integer", "value": 1 },
            },
        }],
    }));
    engine.state.players[0].battlefield.push(test_instance(
        "mana-source",
        mana_source_definition,
        "player-0",
    ));

    let mut activated_definition = test_definition("nonmana-source", "Artifact");
    activated_definition.rules.push(json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    }));
    engine.state.players[0].battlefield.push(test_instance(
        "nonmana-source",
        activated_definition,
        "player-0",
    ));

    let mut split_definition = test_definition("split-spell", "Instant");
    split_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "splitSecond" },
    }));
    engine.state.stack.push(StackObject {
        id: "split-stack".to_string(),
        controller: "player-1".to_string(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        card: test_instance("split-spell", split_definition, "player-1"),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });

    let actions = engine.legal_priority_actions(0);
    assert!(actions.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
    }));
    assert!(actions.iter().all(|action| {
        action.kind == ActionKind::PassPriority
            || (action.kind == ActionKind::ActivateAbility
                && action.decisions.get("manaAbility") == Some(&Value::Bool(true)))
    }));
}

#[test]
fn variable_mana_value_destruction_resolves_against_the_cast_x_value() {
    let mut engine = test_engine(2);
    let mut cheap = test_definition("cheap-artifact", "Artifact");
    cheap.mana_cost = "{2}".to_string();
    let mut expensive = test_definition("expensive-artifact", "Artifact");
    expensive.mana_cost = "{3}".to_string();
    engine.state.players[0].battlefield.extend([
        test_instance("cheap-artifact", cheap, "player-0"),
        test_instance("expensive-artifact", expensive, "player-0"),
    ]);
    let stack_object = StackObject {
        id: "stack:variable-destruction".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "variable-destruction",
            test_definition("variable-destruction", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::from([("xValue".to_string(), Value::from(2))]),
        targets: BTreeMap::new(),
    };
    let mut decisions = stack_object.decisions.clone();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([{
                "kind": "destroyPermanent",
                "permanent": { "kind": "eachPermanent", "where": {
                    "kind": "and", "operands": [
                        { "kind": "cardTypeContains", "value": "Artifact" },
                        { "kind": "compare", "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                          "operator": "<=", "right": { "kind": "decisionResult", "decisionId": "xValue" } }
                    ]
                } },
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut RandomAi::seeded(9),
        )
        .expect("variable mana-value destruction resolves");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "cheap-artifact")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "expensive-artifact")
    );
}

#[test]
fn multi_target_permanent_effects_mutate_every_chosen_target() {
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![
        test_instance(
            "destroy-target-a",
            test_definition("destroy-target-a", "Artifact"),
            "player-1",
        ),
        test_instance(
            "destroy-target-b",
            test_definition("destroy-target-b", "Enchantment"),
            "player-1",
        ),
        test_instance(
            "exile-target-a",
            test_definition("exile-target-a", "Creature"),
            "player-1",
        ),
        test_instance(
            "exile-target-b",
            test_definition("exile-target-b", "Creature"),
            "player-1",
        ),
    ];
    let stack_object = StackObject {
        id: "stack:multi-target-effects".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "multi-target-source",
            test_definition("multi-target-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([
            (
                "destroyTargets:0".to_string(),
                TargetRef::Permanent {
                    instance_id: "destroy-target-a".to_string(),
                },
            ),
            (
                "destroyTargets:1".to_string(),
                TargetRef::Permanent {
                    instance_id: "destroy-target-b".to_string(),
                },
            ),
            (
                "exileTargets:0".to_string(),
                TargetRef::Permanent {
                    instance_id: "exile-target-a".to_string(),
                },
            ),
            (
                "exileTargets:1".to_string(),
                TargetRef::Permanent {
                    instance_id: "exile-target-b".to_string(),
                },
            ),
        ]),
    };

    execute_effects_at_resolution_start(
        &mut engine,
        &json!([
            {
                "kind": "destroyPermanent",
                "permanent": { "kind": "chosenTargets", "id": "destroyTargets" },
            },
            {
                "kind": "exilePermanent",
                "permanent": { "kind": "chosenTargets", "id": "exileTargets" },
            },
        ]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(23),
    )
    .expect("multi-target effects resolve");

    assert!(engine.state.players[1].battlefield.is_empty());
    assert_eq!(engine.state.players[1].graveyard.len(), 2);
    assert_eq!(engine.state.players[1].exile.len(), 2);
    let destroyed = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "permanentDestroyed")
        .collect::<Vec<_>>();
    assert_eq!(destroyed.len(), 2);
    assert!(destroyed.iter().all(|event| {
        event.player_id.as_deref() == Some("player-0")
            && event.detail["destroyedControllerId"] == "player-1"
    }));
}

#[test]
fn generic_legacy_static_and_sacrifice_primitives_use_live_state() {
    let mut engine = test_engine(2);
    let mut colored = test_definition("colored-permanent", "Creature");
    colored.mana_cost = "{G}".to_string();
    let mut colorless = test_definition("colorless-permanent", "Artifact");
    colorless.mana_cost = "{2}".to_string();
    engine.state.players[1].battlefield.extend([
        test_instance("colored-permanent", colored, "player-1"),
        test_instance("colorless-permanent", colorless, "player-1"),
    ]);
    let stack_object = StackObject {
        id: "stack:sacrifice-all-colored".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "sacrifice-source",
            test_definition("sacrifice-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([{
                "kind": "sacrificePermanentsEachPlayer",
                "scope": "allPlayers",
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": {
                    "kind": "compare",
                    "operator": ">=",
                    "left": { "kind": "colorCountOf", "object": { "kind": "candidate" } },
                    "right": { "kind": "integer", "value": 1 },
                },
                "all": true,
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut RandomAi::seeded(29),
        )
        .expect("all matching colored permanents are sacrificed");
    assert_eq!(engine.state.players[1].battlefield.len(), 1);
    assert_eq!(
        engine.state.players[1].battlefield[0].instance_id,
        "colorless-permanent"
    );

    let mut subtype_source = test_instance(
        "subtype-source",
        test_definition("subtype-source", "Enchantment"),
        "player-0",
    );
    subtype_source.definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "setLandSubtype",
            "objects": {
                "kind": "permanents",
                "where": { "kind": "cardTypeContains", "value": "Land" },
            },
            "subtype": "Mountain",
        }],
    })];
    engine.state.players[0].battlefield.push(subtype_source);
    let nonbasic_land = test_instance(
        "nonbasic-land",
        test_definition("nonbasic-land", "Land"),
        "player-0",
    );
    assert_eq!(
        engine.static_basic_land_mana(&nonbasic_land),
        vec![vec!["R".to_string()]]
    );

    let mut tax_source = test_instance(
        "tax-source",
        test_definition("tax-source", "Artifact"),
        "player-0",
    );
    tax_source.definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "additionalCastingCost",
            "players": { "kind": "eachPlayer" },
            "where": null,
            "cost": { "kind": "payMana", "manaCost": "{3}" },
            "condition": { "kind": "notYourTurn" },
        }],
    })];
    engine.state.players[0].battlefield.push(tax_source);
    engine.state.active_player = 0;
    let spell = test_definition("off-turn-spell", "Instant");
    assert!(
        engine
            .casting_additional_mana_costs(&spell, "player-0", &BTreeMap::new())
            .is_empty()
    );
    assert_eq!(
        engine.casting_additional_mana_costs(&spell, "player-1", &BTreeMap::new()),
        vec!["{3}".to_string()]
    );
}

#[test]
fn players_keep_quantity_filtered_permanents_and_sacrifice_the_relative_rest() {
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![
        test_instance(
            "kept-artifact",
            test_definition("kept-artifact", "Artifact"),
            "player-1",
        ),
        test_instance(
            "extra-artifact",
            test_definition("extra-artifact", "Artifact"),
            "player-1",
        ),
        test_instance(
            "kept-creature",
            test_definition("kept-creature", "Creature"),
            "player-1",
        ),
        test_instance(
            "extra-enchantment",
            test_definition("extra-enchantment", "Enchantment"),
            "player-1",
        ),
        test_instance(
            "unaffected-land",
            test_definition("unaffected-land", "Land"),
            "player-1",
        ),
    ];
    let stack_object = StackObject {
        id: "stack:keep-then-sacrifice".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "keep-then-sacrifice-source",
            test_definition("keep-then-sacrifice-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([
              {
                "kind": "forEachPlayer",
                "players": {
                  "kind": "opponentsOf",
                  "player": {
                    "kind": "controllerOf",
                    "object": {
                      "kind": "self"
                    }
                  }
                },
                "bind": "selectingPlayer",
                "effects": [
                  {
                    "kind": "bind",
                    "id": "selectionCandidates",
                    "value": {
                      "kind": "eachPermanent",
                      "player": {
                        "kind": "boundValue",
                        "id": "selectingPlayer"
                      },
                      "where": {
                        "kind": "not",
                        "operand": {
                          "kind": "cardTypeContains",
                          "value": "Land"
                        }
                      }
                    }
                  },
                  {
                    "kind": "chooseCards",
                    "id": "keptPermanentsGroup0",
                    "player": {
                      "kind": "boundValue",
                      "id": "selectingPlayer"
                    },
                    "from": {
                      "kind": "boundObjects",
                      "binding": "selectionCandidates"
                    },
                    "where": {
                      "kind": "cardTypeContains",
                      "value": "Artifact"
                    },
                    "count": {
                      "kind": "integer",
                      "value": 1
                    }
                  },
                  {
                    "kind": "chooseCards",
                    "id": "keptPermanentsGroup1",
                    "player": {
                      "kind": "boundValue",
                      "id": "selectingPlayer"
                    },
                    "from": {
                      "kind": "setDifference",
                      "left": {
                        "kind": "boundObjects",
                        "binding": "selectionCandidates"
                      },
                      "right": {
                        "kind": "decisionResult",
                        "decisionId": "keptPermanentsGroup0"
                      }
                    },
                    "where": {
                      "kind": "cardTypeContains",
                      "value": "Creature"
                    },
                    "count": {
                      "kind": "integer",
                      "value": 1
                    }
                  }
                ],
                "collect": {
                  "bind": "unkeptPermanents",
                  "objects": {
                    "kind": "setDifference",
                    "left": {
                      "kind": "setDifference",
                      "left": {
                        "kind": "boundObjects",
                        "binding": "selectionCandidates"
                      },
                      "right": {
                        "kind": "decisionResult",
                        "decisionId": "keptPermanentsGroup0"
                      }
                    },
                    "right": {
                      "kind": "decisionResult",
                      "decisionId": "keptPermanentsGroup1"
                    }
                  }
                }
              },
              {
                "kind": "sacrificePermanents",
                "player": {
                  "kind": "eachPlayer"
                },
                "objects": {
                  "kind": "boundObjects",
                  "binding": "unkeptPermanents"
                }
              }
            ]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("each opponent keeps the requested selections and sacrifices the rest");

    let battlefield = engine.state.players[1]
        .battlefield
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<BTreeSet<_>>();
    assert!(battlefield.contains("unaffected-land"));
    assert!(battlefield.contains("kept-creature"));
    assert_eq!(battlefield.len(), 3);
    assert_eq!(engine.state.players[1].graveyard.len(), 2);
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "extra-enchantment")
    );
}

#[test]
fn activated_declarations_bind_source_counter_variables_before_filtering_cards() {
    let mut engine = test_engine(2);
    let mut source = test_instance(
        "counter-source",
        test_definition("counter-source", "Artifact"),
        "player-0",
    );
    source.counters.insert("charge".to_string(), 2);
    engine.state.players[0].battlefield.push(source);
    for mana_value in [2, 3] {
        let mut creature = test_definition(&format!("creature-{mana_value}"), "Creature");
        creature.mana_cost = format!("{{{mana_value}}}");
        engine.state.players[0].hand.push(test_instance(
            &format!("creature-{mana_value}"),
            creature,
            "player-0",
        ));
    }
    let rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "handCard",
                "minimum": 0,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "hand",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                    "where": {
                        "kind": "compare",
                        "operator": "==",
                        "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                        "right": {
                            "kind": "countCounters",
                            "object": { "kind": "self" },
                            "counter": "charge",
                        },
                    },
                },
            }],
        },
        "effects": [{
            "kind": "moveTargetCard",
            "card": { "kind": "chosenTarget", "id": "handCard" },
            "to": "battlefield",
            "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            "tapped": false,
        }],
    });
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_activated_rule(&rule, "player-0", "counter-source")
        .expect("counter-bound declarations are generated");
    assert!(
        declarations
            .iter()
            .any(|declaration| declaration.targets.is_empty())
    );
    assert!(declarations.iter().any(|declaration| {
        declaration.targets.get("handCard")
            == Some(&TargetRef::Card {
                instance_id: "creature-2".to_string(),
            })
    }));
    assert!(declarations.iter().all(|declaration| {
        declaration.targets.get("handCard")
            != Some(&TargetRef::Card {
                instance_id: "creature-3".to_string(),
            })
    }));
}

#[test]
fn card_type_threshold_static_modifiers_follow_live_graveyard_contents() {
    let mut engine = test_engine(2);
    let condition = json!({
        "kind": "compare",
        "operator": ">=",
        "left": {
            "kind": "countDistinctCardTypes",
            "zone": {
                "kind": "graveyard",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
        },
        "right": { "kind": "integer", "value": 4 },
    });
    let mut source_definition = test_definition("threshold-source", "Creature");
    source_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [
            {
                "kind": "modifyPowerToughness",
                "objects": { "kind": "self" },
                "power": { "kind": "integer", "value": 2 },
                "toughness": { "kind": "integer", "value": 2 },
                "condition": condition,
            },
            {
                "kind": "grantKeyword",
                "objects": { "kind": "self" },
                "keyword": "flying",
                "condition": condition,
            },
            {
                "kind": "attackEachCombatIfAble",
                "object": { "kind": "self" },
                "condition": condition,
            },
        ],
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "threshold-source",
        source_definition,
        "player-0",
    ));
    for (id, type_line) in [
        ("grave-artifact", "Artifact"),
        ("grave-instant", "Instant"),
        ("grave-land", "Land"),
        ("grave-sorcery", "Sorcery"),
    ] {
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, type_line),
            "player-0",
        ));
    }

    let source = engine.state.players[0].battlefield[0].clone();
    assert_eq!(engine.current_power(&source), 4);
    assert!(engine.permanent_has_keyword(&source, "flying"));
    assert!(engine.permanent_has_self_static_modifier(&source, "attackEachCombatIfAble"));

    engine.state.players[0].graveyard.pop();
    assert_eq!(engine.current_power(&source), 2);
    assert!(!engine.permanent_has_keyword(&source, "flying"));
    assert!(!engine.permanent_has_self_static_modifier(&source, "attackEachCombatIfAble"));
}

#[test]
fn off_battlefield_mana_ability_exiles_its_source_and_resolves_without_the_stack() {
    let mut engine = test_engine(2);
    let mut source = test_instance(
        "hand-mana-source",
        test_definition("hand-mana-source", "Creature"),
        "player-0",
    );
    source.definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "activationZone": "hand",
        "costs": [{
            "kind": "exileSource",
            "object": { "kind": "self" },
            "zone": "hand",
        }],
        "effects": [{
            "kind": "addMana",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "mana": "{R}",
        }],
    })];
    engine.state.players[0].hand.push(source);

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("hand-mana-source")
                && action.decisions["offBattlefieldActivation"] == true
        })
        .expect("the hand mana ability is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(37))
        .expect("the hand mana ability resolves immediately");

    assert!(engine.state.stack.is_empty());
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| card.instance_id != "hand-mana-source")
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "hand-mana-source")
    );
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    assert_eq!(engine.state.players[0].mana_pool[0].symbol, "R");
}

#[test]
fn target_groups_can_be_constrained_to_one_zone_owner() {
    let mut engine = test_engine(2);
    for player_index in 0..2 {
        for card_index in 0..2 {
            let card_id = format!("grave-{player_index}-{card_index}");
            engine.state.players[player_index]
                .graveyard
                .push(test_instance(
                    &card_id,
                    test_definition(&card_id, "Creature"),
                    &format!("player-{player_index}"),
                ));
        }
    }

    let mut source = test_instance(
        "same-graveyard-source",
        test_definition("same-graveyard-source", "Artifact"),
        "player-0",
    );
    source.definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetCards",
                "minimum": 0,
                "maximum": 2,
                "candidates": {
                    "kind": "cards",
                    "zone": { "kind": "anyGraveyard" },
                    "where": null,
                },
                "selectionConstraint": {
                    "kind": "sameZoneOwner",
                    "zone": "graveyard",
                },
            }],
        },
        "effects": [{
            "kind": "exileTargetCards",
            "cards": { "kind": "chosenTargets", "id": "targetCards" },
        }],
    })];
    engine.state.players[0].battlefield.push(source);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_activated_rule(
            &engine.state.players[0].battlefield[0].definition.rules[0].clone(),
            "player-0",
            "same-graveyard-source",
        )
        .expect("same-zone-owner target declarations are supported");
    let pairs = declarations
        .iter()
        .filter_map(|declaration| {
            let targets = declaration
                .targets
                .values()
                .filter_map(|target| match target {
                    TargetRef::Card { instance_id } => Some(instance_id.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            (targets.len() == 2).then_some(targets)
        })
        .collect::<Vec<_>>();
    assert_eq!(pairs.len(), 2, "one pair must be available per graveyard");
    assert!(pairs.iter().all(|targets| {
        engine.card_zone_owner_id(targets[0], "graveyard")
            == engine.card_zone_owner_id(targets[1], "graveyard")
    }));
}

#[test]
fn off_battlefield_activation_costs_use_numeric_reductions() {
    let mut engine = test_engine(2);
    for index in 0..2 {
        let legendary = test_instance(
            &format!("legendary-{index}"),
            test_definition(&format!("legendary-{index}"), "Legendary Creature"),
            "player-0",
        );
        engine.state.players[0].battlefield.push(legendary);
    }
    engine.state.players[1].battlefield.push(test_instance(
        "return-target",
        test_definition("return-target", "Creature"),
        "player-1",
    ));
    for index in 0..2 {
        engine.state.players[0].battlefield.push(test_instance(
            &format!("channel-mana-source-{index}"),
            test_definition(
                &format!("channel-mana-source-{index}"),
                "Basic Land - Island",
            ),
            "player-0",
        ));
    }
    let mut source = test_instance(
        "channel-source",
        test_definition("channel-source", "Legendary Land"),
        "player-0",
    );
    source.definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "activationZone": "hand",
        "costs": [
            { "kind": "payMana", "manaCost": "{3}{U}" },
            { "kind": "discardCard", "card": { "kind": "self" } },
        ],
        "manaCostReduction": {
            "kind": "countPermanents",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": {
                "kind": "and",
                "operands": [
                    { "kind": "isLegendary" },
                    { "kind": "cardTypeContains", "value": "Creature" },
                ],
            },
        },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetPermanent",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "returnToOwnersHand",
            "object": { "kind": "chosenTarget", "id": "targetPermanent" },
        }],
    })];
    assert!(
        activated_rule_supported(&source.definition.rules[0]),
        "the reduced off-battlefield activation must be recursively executable: {}",
        source.definition.rules[0]
    );
    engine.state.players[0].battlefield.push(test_instance(
        "channel-source-on-battlefield",
        source.definition.to_definition(),
        "player-0",
    ));
    engine.state.players[0].hand.push(source);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let legal_actions = engine.legal_priority_actions(0);
    assert!(
        legal_actions.iter().all(|action| {
            action.card_instance_id.as_deref() != Some("channel-source-on-battlefield")
        }),
        "an activation restricted to the hand must not be published from the battlefield"
    );
    let action = legal_actions
            .iter()
            .into_iter()
            .find(|action| {
                action.card_instance_id.as_deref() == Some("channel-source")
                    && action.targets.get("targetPermanent")
                        == Some(&TargetRef::Permanent {
                            instance_id: "return-target".to_string(),
                        })
            })
            .unwrap_or_else(|| {
                panic!(
                    "two generic mana are removed from the hand activation cost; actions={legal_actions:#?}"
                )
            });
    assert_eq!(action.payment_sources.len(), 2);
    engine
        .apply_priority_action(action, &mut RandomAi::seeded(92))
        .expect("the reduced channel ability pays mana and discards its source once");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| card.instance_id != "channel-source")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "channel-source")
    );
    assert!(engine.state.stack.iter().any(|object| {
        object.card.instance_id == "channel-source"
            && object.ability_kind.as_deref() == Some("activatedAbility")
    }));
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.instance_id.starts_with("channel-mana-source-"))
            .all(|card| card.tapped)
    );
}

#[test]
fn targeted_player_can_copy_the_resolving_spell() {
    let mut engine = test_engine(2);
    for index in 0..2 {
        let card_id = format!("discarded-{index}");
        engine.state.players[1].hand.push(test_instance(
            &card_id,
            test_definition(&card_id, "Creature"),
            "player-1",
        ));
    }
    let initial_hand_len = engine.state.players[1].hand.len();
    let initial_graveyard_len = engine.state.players[1].graveyard.len();
    let stack_object = StackObject {
        id: "stack:resolving-copy-source".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "resolving-copy-source",
            test_definition("resolving-copy-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([
                {
                    "kind": "discardCards",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                    "count": { "kind": "integer", "value": 2 },
                },
                {
                    "kind": "optionalEffects",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                    "effects": [{
                        "kind": "copyResolvingStackObject",
                        "controller": { "kind": "chosenTarget", "id": "targetPlayer" },
                        "mayChooseNewTargets": false,
                    }],
                },
            ]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the target discards and accepts a copy of the resolving spell");
    assert_eq!(engine.state.players[1].hand.len(), initial_hand_len - 2);
    assert_eq!(
        engine.state.players[1].graveyard.len(),
        initial_graveyard_len + 2
    );
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].controller, "player-1");
    assert!(is_spell_copy(&engine.state.stack[0].card));
}

#[test]
fn optional_library_shuffle_publishes_distinct_keep_and_shuffle_actions() {
    struct ShuffleChoiceProvider {
        labels: Vec<String>,
        prompt: Option<String>,
    }

    impl DecisionProvider for ShuffleChoiceProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            self.labels = request
                .options
                .iter()
                .map(|action| action.label.clone())
                .collect();
            self.prompt = request.choice.as_ref().and_then(|choice| match choice {
                DecisionChoice::OptionSelection { prompt, .. } => Some(prompt.clone()),
                _ => None,
            });
            Ok(0)
        }
    }

    let mut engine = test_engine(2);
    let stack_object = StackObject {
        id: "stack:ponder".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("ponder", test_definition("Ponder", "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "optionalEffects",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        "effects": [{
            "kind": "shuffleZone",
            "zone": {
                "kind": "library",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
        }],
    });
    let mut provider = ShuffleChoiceProvider {
        labels: Vec::new(),
        prompt: None,
    };

    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the optional shuffle decision resolves");

    assert_eq!(provider.prompt.as_deref(), Some("Shuffle the library?"));
    assert_eq!(
        provider.labels,
        [
            "Choose Keep the current order".to_string(),
            "Choose Shuffle the library".to_string(),
        ]
    );
}

#[test]
fn conditional_draw_replacements_add_to_the_draw_event() {
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    let mut source = test_instance(
        "draw-replacement-source",
        test_definition("draw-replacement-source", "Creature"),
        "player-0",
    );
    source.definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "condition": {
            "kind": "compare",
            "operator": "<=",
            "left": {
                "kind": "countCards",
                "zone": {
                    "kind": "hand",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
                "where": null,
            },
            "right": { "kind": "integer", "value": 1 },
        },
        "modifiers": [{
            "kind": "increaseDrawReplacementCount",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    })];
    assert!(battlefield_static_rule_supported(
        &source.definition.rules[0]
    ));
    engine.state.players[0].battlefield.push(source);
    let initial_library_len = engine.state.players[0].library.len();

    engine
        .draw_cards_without_state_check("player-0", 2)
        .expect("the draw replacement applies to the complete draw event");
    assert_eq!(engine.state.players[0].hand.len(), 3);
    assert_eq!(
        engine.state.players[0].library.len(),
        initial_library_len - 3
    );
}

#[test]
fn source_limited_variable_mana_counts_the_target_opponents_permanents() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "main-phase-mana-source",
        test_definition("main-phase-mana-source", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(source.clone());
    for index in 0..2 {
        engine.state.players[1].battlefield.push(test_instance(
            &format!("island-{index}"),
            test_definition(&format!("island-{index}"), "Basic Land - Island"),
            "player-1",
        ));
    }
    let stack_object = StackObject {
        id: "stack:main-phase-mana".to_string(),
        controller: "player-0".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetOpponent".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    // The source added no mana this turn: no `manaAdded` event of its own.
    let condition = json!({
        "kind": "not",
        "operand": {
            "kind": "compare",
            "operator": ">=",
            "left": {
                "kind": "countEventsThisTurn",
                "event": "manaAdded",
                "object": { "kind": "self" },
            },
            "right": { "kind": "integer", "value": 1 },
        },
    });
    assert!(condition_supported(&condition));
    assert!(engine.condition_value_with_source(
        &condition,
        "player-0",
        &BTreeMap::new(),
        Some(&source),
    ));
    engine
        .execute_effects(
            &json!([{
                "kind": "addMana",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "mana": {
                    "kind": "chooseColor",
                    "amount": {
                        "kind": "countPermanents",
                        "player": { "kind": "chosenTarget", "id": "targetOpponent" },
                        "where": { "kind": "subtypeContains", "value": "Island" },
                    },
                },
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("variable mana is added from the opponent's Island count");
    assert_eq!(engine.state.players[0].mana_pool.len(), 2);
    assert!(!engine.condition_value_with_source(
        &condition,
        "player-0",
        &BTreeMap::new(),
        Some(&source),
    ));
}

#[test]
fn dungeon_effects_persist_to_the_right_turn_and_link_drawn_cards() {
    let mut engine = test_engine(2);
    let target = test_instance(
        "dungeon-target",
        test_definition("dungeon-target", "Creature"),
        "player-1",
    );
    engine.state.players[1].battlefield.push(target.clone());
    let stack_object = StackObject {
        id: "stack:dungeon-room".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "dungeon-source",
            test_definition("dungeon-source", "Dungeon"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("dungeonRoom".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: target.instance_id.clone(),
            },
        )]),
    };
    let until_next_turn = json!({
        "kind": "untilNextTurn",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([
            {
                "kind": "grantKeyword",
                "object": { "kind": "chosenTarget", "id": "targetPermanent" },
                "keyword": "cantAttack",
                "duration": until_next_turn,
            },
            {
                "kind": "modifyPowerToughness",
                "object": { "kind": "chosenTarget", "id": "targetPermanent" },
                "power": { "kind": "integer", "value": -4 },
                "toughness": { "kind": "integer", "value": 0 },
                "duration": until_next_turn,
            },
        ]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the dungeon room installs next-turn modifiers");
    let live_target = &engine.state.players[1].battlefield[0];
    assert!(engine.permanent_has_keyword(live_target, "cantAttack"));
    assert_eq!(engine.current_power(live_target), -2);
    engine.state.turn_number = 2;
    let live_target = &engine.state.players[1].battlefield[0];
    assert!(engine.permanent_has_keyword(live_target, "cantAttack"));
    assert_eq!(engine.current_power(live_target), -2);
    engine.state.turn_number = 3;
    let live_target = &engine.state.players[1].battlefield[0];
    assert!(!engine.permanent_has_keyword(live_target, "cantAttack"));
    assert_eq!(engine.current_power(live_target), 2);

    engine.state.turn_number = 1;
    engine.state.players[0].hand.clear();
    engine.state.players[0].library.clear();
    for index in 0..3 {
        let card_id = format!("drawn-spell-{index}");
        let mut definition = test_definition(&card_id, "Instant");
        definition.rules = vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        })];
        engine.state.players[0]
            .library
            .push(test_instance(&card_id, definition, "player-0"));
    }
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([
                {
                    "kind": "drawCards",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "count": { "kind": "integer", "value": 3 },
                    "bind": "drawnCards",
                },
                {
                    "kind": "revealCards",
                    "cards": { "kind": "boundObjects", "binding": "drawnCards" },
                }
            ]),
            &stack_object,
            &mut bindings,
            &mut decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("drawn cards remain linked through their reveal");
    assert!(matches!(
        bindings.get("drawnCards"),
        Some(RuntimeBinding::Objects(card_ids)) if card_ids.len() == 3
    ));
    assert_eq!(
        engine
            .cast_without_paying_actions_from_zone(
                0,
                &engine.state.players[0].hand,
                "duringResolution",
                "hand",
            )
            .expect("shared fallible casting declarations")
            .len(),
        3,
        "all three linked instants must be castable from their actual zone",
    );
    engine
        .execute_effects(
            &json!([{
                "kind": "castAnyNumber",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "cards": { "kind": "boundObjects", "binding": "drawnCards" },
                "where": { "kind": "canBeCastAsSpell" },
                "timing": { "kind": "duringResolution" },
                "withoutPayingManaCost": true,
                "alternativeCostsAllowed": false,
                "additionalCostsApply": true,
                "variableManaValue": { "kind": "integer", "value": 0 },
                "sourceZone": "hand",
                "maximum": { "kind": "integer", "value": 1 },
            }]),
            &stack_object,
            &mut bindings,
            &mut decisions,
            &mut CastSpellDecisionProvider,
        )
        .expect("one linked card can be cast from hand without paying");
    assert_eq!(decisions["spellsCastWithoutPaying"], 1);
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.players[0].hand.len(), 2);
}

#[test]
fn dungeon_entry_procedures_and_final_room_effects_are_data_driven() {
    let mut restricted = test_definition("restricted-dungeon", "Dungeon - Test");
    restricted.rules = vec![
        json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": { "kind": "battlefield" },
            "modifiers": [{
                "kind": "dungeonEntryRestriction",
                "procedure": "venture into the Deep Vault",
            }],
        }),
        json!({
            "kind": "dungeonRoom",
            "room": "Sealed Door",
            "nextRooms": ["Final Vault"],
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        }),
        json!({
            "kind": "dungeonRoom",
            "room": "Final Vault",
            "nextRooms": [],
            "effects": [],
        }),
    ];
    let mut open = test_definition("open-dungeon", "Dungeon - Test");
    open.rules = vec![json!({
        "kind": "dungeonRoom",
        "room": "Open Door",
        "nextRooms": ["Exit"],
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    })];
    let source = test_instance(
        "venture-source",
        test_definition("venture-source", "Creature"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:venture".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };

    let mut regular_engine = test_engine(2);
    regular_engine.state.game_pieces = vec![restricted.clone(), open.clone()];
    regular_engine
        .venture_into_dungeon(
            &stack_object,
            &mut NamedOptionDecisionProvider {
                option: "open-dungeon",
            },
            "player-0",
            None,
        )
        .expect("ordinary venture enters an unrestricted Dungeon");
    let offered = regular_engine
        .state
        .game_pieces
        .iter()
        .filter(|piece| has_card_type(piece, "Dungeon"))
        .map(|piece| piece.name.as_str())
        .collect::<Vec<_>>();
    assert!(
        offered.contains(&"Undercity") && offered.contains(&"Tomb of Annihilation"),
        "outside-game canonical dungeons remain available alongside fixtures: {offered:?}"
    );
    assert!(regular_engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("dungeonPosition")
            && modifier["dungeonId"] == open.id
            && modifier["room"] == "Open Door"
    }));

    let mut special_engine = test_engine(2);
    special_engine.state.game_pieces = vec![restricted.clone(), open];
    special_engine
        .venture_into_dungeon(
            &stack_object,
            &mut EmeritusDecisionProvider,
            "player-0",
            Some("venture into the Deep Vault"),
        )
        .expect("a named venture procedure enters its matching restricted Dungeon");
    assert!(special_engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("dungeonPosition")
            && modifier["dungeonId"] == restricted.id
            && modifier["room"] == "Sealed Door"
    }));

    let mut effect_engine = test_engine(2);
    effect_engine.state.players[0].library.clear();
    for index in 0..9 {
        effect_engine.state.players[0].library.push(test_instance(
            &format!("vault-spell-{index}"),
            test_definition(&format!("vault-spell-{index}"), "Instant"),
            "player-0",
        ));
    }
    let creature = test_instance(
        "vault-creature",
        test_definition("vault-creature", "Creature"),
        "player-0",
    );
    effect_engine.state.players[0]
        .library
        .push(creature.clone());
    effect_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture library cards are admitted");
    let mut effect_bindings = BTreeMap::new();
    let mut effect_decisions = BTreeMap::new();
    effect_engine
            .execute_effects(
                &json!([
                    {
                        "kind": "lookAtTopCards",
                        "zone": { "kind": "library", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
                        "count": { "kind": "integer", "value": 10 },
                        "bind": "revealedTopCards",
                    },
                    {
                        "kind": "revealCards",
                        "cards": { "kind": "boundObjects", "binding": "revealedTopCards" },
                    },
                    {
                        "kind": "chooseCards",
                        "id": "revealedPermanent",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "from": { "kind": "boundObjects", "binding": "revealedTopCards" },
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                        "minimum": { "kind": "integer", "value": 1 },
                        "maximum": { "kind": "integer", "value": 1 },
                    },
                    {
                        "kind": "moveCards",
                        "cards": { "kind": "decisionResult", "decisionId": "revealedPermanent" },
                        "to": { "kind": "battlefield", "player": { "kind": "controllerOf", "object": { "kind": "self" } }, "tapped": false },
                    },
                    {
                        "kind": "putCounters",
                        "permanent": { "kind": "decisionResult", "decisionId": "revealedPermanent" },
                        "counter": "+1/+1",
                        "count": { "kind": "integer", "value": 3 },
                    },
                    {
                        "kind": "grantKeyword",
                        "object": { "kind": "decisionResult", "decisionId": "revealedPermanent" },
                        "keyword": "hexproof",
                        "duration": { "kind": "untilNextTurn", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
                    },
                    {
                        "kind": "shuffleZone",
                        "zone": { "kind": "library", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
                    }
                ]),
                &stack_object,
                &mut effect_bindings,
                &mut effect_decisions,
                &mut EmeritusDecisionProvider,
            )
            .expect("the final room moves and modifies the selected revealed card");
    assert_eq!(
        effect_decisions["revealedPermanent"],
        json!([creature.instance_id])
    );
    assert_eq!(effect_engine.state.players[0].library.len(), 9);
    let permanent = effect_engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == creature.instance_id)
        .expect("the selected creature entered the battlefield");
    assert_eq!(permanent.counters.get("+1/+1"), Some(&3));
    assert!(effect_engine.permanent_has_keyword(permanent, "hexproof"));
}

#[test]
fn acererak_returns_to_hand_and_enters_a_dungeon_until_tomb_is_completed() {
    let trigger = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [{
            "kind": "conditionalEffect",
            "condition": {
                "kind": "not",
                "operand": {
                    "kind": "completedDungeon",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "name": "Tomb of Annihilation"
                }
            },
            "then": [
                { "kind": "returnToOwnersHand", "object": { "kind": "self" } },
                { "kind": "ventureDungeon", "player": { "kind": "controllerOf", "object": { "kind": "self" } } }
            ],
            "else": []
        }]
    });
    let mut acererak_definition = test_definition("acererak", "Legendary Creature - Zombie Wizard");
    acererak_definition.name = "Acererak the Archlich".to_string();
    acererak_definition.rules = vec![trigger];
    let acererak = test_instance("acererak", acererak_definition, "player-0");
    let mut tomb = test_definition("tomb-of-annihilation", "Dungeon");
    tomb.name = "Tomb of Annihilation".to_string();
    tomb.is_game_piece = true;
    tomb.rules = vec![json!({
        "kind": "dungeonRoom",
        "room": "Trapped Entry",
        "nextRooms": ["Veils of Fear", "Sandfall Cell"],
        "effects": []
    })];

    let mut engine = test_engine(2);
    engine.state.game_pieces = vec![tomb];
    engine.state.players[0].battlefield.push(acererak.clone());
    engine.enqueue_enter_battlefield_triggers(&acererak);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut NamedOptionDecisionProvider {
            option: "Tomb of Annihilation",
        })
        .expect("Acererak's incomplete-Tomb trigger resolves");

    assert!(engine.state.players[0].battlefield.is_empty());
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| { card.definition.name == "Acererak the Archlich" })
    );
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("dungeonPosition")
            && modifier["dungeonId"] == "tomb-of-annihilation"
            && modifier["room"] == "Trapped Entry"
    }));
}

#[test]
fn copying_a_permanent_retains_the_resolving_ability_and_object_state() {
    let retained_rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [
            { "kind": "payMana", "manaCost": "{2}" },
            { "kind": "tap", "object": { "kind": "self" } }
        ],
        "effects": [{
            "kind": "becomeCopyOfPermanent",
            "object": { "kind": "self" },
            "copy": { "kind": "chosenTarget", "id": "copyTarget" },
            "retainResolvingAbility": true,
        }],
    });
    let mut source_definition = test_definition("copy-source", "Land");
    source_definition.rules = vec![retained_rule.clone()];
    let mut source = test_instance("copy-source-instance", source_definition, "player-0");
    source.tapped = true;
    source.counters.insert("storage".to_string(), 2);

    let copied_rule = json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "mana": "{U}",
        }],
    });
    let mut target_definition = test_definition("copied-island", "Land - Island");
    target_definition.name = "Copied Island".to_string();
    target_definition.rules = vec![copied_rule.clone()];
    let target = test_instance("copy-target-instance", target_definition, "player-1");

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[1].battlefield.push(target.clone());
    let stack_object = StackObject {
        id: "stack:copy-permanent".to_string(),
        controller: "player-0".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(retained_rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "copyTarget".to_string(),
            TargetRef::Permanent {
                instance_id: target.instance_id,
            },
        )]),
    };
    engine
        .execute_effects(
            &json!([{
                "kind": "becomeCopyOfPermanent",
                "object": { "kind": "self" },
                "copy": { "kind": "chosenTarget", "id": "copyTarget" },
                "retainResolvingAbility": true,
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the source becomes a copy without becoming a new object");

    let copied = &engine.state.players[0].battlefield[0];
    assert_eq!(copied.instance_id, "copy-source-instance");
    assert_eq!(copied.definition.name, "Copied Island");
    assert_eq!(copied.definition.type_line, "Land - Island");
    assert!(copied.definition.rules.contains(&copied_rule));
    assert!(copied.definition.rules.contains(&retained_rule));
    assert!(copied.tapped);
    assert_eq!(copied.counters.get("storage"), Some(&2));
}

#[test]
fn minimum_casting_mana_applies_after_other_cost_changes_only_while_untapped() {
    let mut floor_definition = test_definition("mana-floor", "Artifact");
    floor_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "minimumCastingMana",
            "players": { "kind": "eachPlayer" },
            "where": null,
            "amount": { "kind": "integer", "value": 3 },
            "whileSourceUntapped": true,
        }],
    })];
    let floor = test_instance("mana-floor-instance", floor_definition, "player-0");
    let mut spell = test_definition("two-mana-spell", "Sorcery");
    spell.mana_cost = "{1}{B}".to_string();
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(floor);

    let floored = engine.casting_mana_costs(&spell, "player-1", &BTreeMap::new());
    assert_eq!(
        floored
            .iter()
            .map(|cost| mana_cost_mana_amount(cost))
            .sum::<i32>(),
        3
    );
    assert!(floored.iter().any(|cost| cost == "{1}"));

    engine.state.players[0].battlefield[0].tapped = true;
    let unchanged = engine.casting_mana_costs(&spell, "player-1", &BTreeMap::new());
    assert_eq!(
        unchanged
            .iter()
            .map(|cost| mana_cost_mana_amount(cost))
            .sum::<i32>(),
        2
    );
}

#[test]
fn shared_casting_permission_controls_both_flash_timing_and_free_cost() {
    let mut source_definition = test_definition("shared-permission", "Enchantment");
    source_definition.name = "Aluren".to_string();
    source_definition.rules = no_lands_rules(
        "Aluren",
        "Enchantment",
        Some("{2}{G}{G}"),
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
    );
    let source = test_instance("shared-permission-instance", source_definition, "player-0");
    let mut eligible = test_definition("eligible-creature", "Creature");
    eligible.mana_cost = "{2}{G}".to_string();
    let mut expensive = test_definition("expensive-creature", "Creature");
    expensive.mana_cost = "{3}{G}".to_string();
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(source);

    assert!(engine.card_casts_with_static_flash("player-0", &eligible, "hand"));
    assert!(engine.card_casts_with_static_flash("player-1", &eligible, "hand"));
    assert!(!engine.card_casts_with_static_flash("player-1", &eligible, "graveyard"));
    assert!(!engine.card_casts_with_static_flash("player-1", &expensive, "hand"));

    // The waived base cost is a selected casting route: with no mana and
    // outside their own turn, the opponent can still cast the eligible
    // creature through the shared permission, but not the expensive one.
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[1].hand = vec![
        test_instance("eligible-creature", eligible.clone(), "player-1"),
        test_instance("expensive-creature", expensive.clone(), "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let opponent_casts = engine
        .legal_priority_actions(1)
        .into_iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .collect::<Vec<_>>();
    assert!(opponent_casts.iter().any(|action| {
        action.card_instance_id.as_deref() == Some("eligible-creature")
            && action.decisions.get("withoutPayingManaCost") == Some(&Value::Bool(true))
    }));
    assert!(
        !opponent_casts
            .iter()
            .any(|action| action.card_instance_id.as_deref() == Some("expensive-creature"))
    );

    let hand_cast = BTreeMap::from([(
        "castSourceZone".to_string(),
        Value::String("hand".to_string()),
    )]);
    let normal_costs = engine.casting_mana_costs(&expensive, "player-1", &hand_cast);
    assert_eq!(
        normal_costs
            .iter()
            .map(|cost| mana_cost_mana_amount(cost))
            .sum::<i32>(),
        4
    );
}

#[test]
fn variable_player_counter_payment_drives_the_following_sweep() {
    struct MaximumNumberProvider;
    impl DecisionProvider for MaximumNumberProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            request
                .options
                .len()
                .checked_sub(1)
                .ok_or_else(|| EngineError::new("test decision has no option"))
        }

        fn choose_number(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<i32, EngineError> {
            decision_number_bounds(request)
                .map(|(_, maximum)| maximum)
                .ok_or_else(|| EngineError::new("test decision is not numeric"))
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0]
        .counters
        .insert("energy".to_string(), 1);
    let mut cheap_definition = test_definition("cheap-target", "Artifact Creature");
    cheap_definition.mana_cost = "{4}".to_string();
    let cheap = test_instance("cheap-target", cheap_definition, "player-1");
    let mut expensive_definition = test_definition("expensive-target", "Enchantment");
    expensive_definition.mana_cost = "{5}".to_string();
    let expensive = test_instance("expensive-target", expensive_definition, "player-1");
    let land = test_instance(
        "nonmatching-land",
        test_definition("nonmatching-land", "Land"),
        "player-1",
    );
    engine.state.players[1]
        .battlefield
        .extend([cheap.clone(), expensive.clone(), land.clone()]);
    let source = test_instance(
        "counter-sweep-source",
        test_definition("counter-sweep-source", "Sorcery"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:counter-sweep".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut decisions = BTreeMap::from([("xValue".to_string(), Value::from(3))]);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([
                {
                    "kind": "addPlayerCounters",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "counter": "energy",
                    "count": { "kind": "decisionResult", "decisionId": "xValue" },
                },
                {
                    "kind": "chooseNumber",
                    "id": "paidPlayerCounters",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "minimum": { "kind": "integer", "value": 0 },
                    "maximum": {
                        "kind": "countPlayerCounters",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "counter": "energy",
                    },
                },
                {
                    "kind": "removePlayerCounters",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "counter": "energy",
                    "count": { "kind": "decisionResult", "decisionId": "paidPlayerCounters" },
                },
                {
                    "kind": "destroyPermanent",
                    "permanent": { "kind": "eachPermanent", "where": {
                        "kind": "and", "operands": [
                            { "kind": "or", "operands": [
                                { "kind": "cardTypeContains", "value": "Artifact" },
                                { "kind": "cardTypeContains", "value": "Creature" },
                                { "kind": "cardTypeContains", "value": "Enchantment" }
                            ] },
                            { "kind": "compare", "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                              "operator": "<=", "right": { "kind": "decisionResult", "decisionId": "paidPlayerCounters" } }
                        ]
                    } },
                }
            ]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut MaximumNumberProvider,
        )
        .expect("the selected counter payment determines the sweep threshold");

    assert_eq!(decisions["paidPlayerCounters"], 4);
    assert_eq!(engine.state.players[0].counters.get("energy"), Some(&0));
    assert!(engine.permanent_position(&cheap.instance_id).is_none());
    assert!(engine.permanent_position(&expensive.instance_id).is_some());
    assert!(engine.permanent_position(&land.instance_id).is_some());
}

#[test]
fn colors_spent_counts_activated_and_pooled_mana_for_conditional_effects() {
    let mana_payment = json!([
        { "lifePaid": 0, "mana": ["W", "U"], "ruleIndex": 0, "sourceId": "source-a" },
        { "lifePaid": 0, "mana": ["U", "C", "B"], "ruleIndex": 0, "sourceId": "source-b" },
        { "kind": "manaPaymentMetadata", "cantBeCountered": false, "manaPoolSymbols": ["R", "C"] }
    ]);
    let mut decisions = BTreeMap::from([("manaPayment".to_string(), mana_payment)]);
    assert_eq!(mana_colors_spent_from_cast_decisions(&decisions), 4);

    let mut target_definition = test_definition("converge-target", "Artifact");
    target_definition.mana_cost = "{4}".to_string();
    let target = test_instance("converge-target", target_definition, "player-1");
    let source = test_instance(
        "converge-source",
        test_definition("converge-source", "Sorcery"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:converge".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: decisions.clone(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: target.instance_id.clone(),
            },
        )]),
    };
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield.push(target.clone());
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([{
            "kind": "conditional",
            "condition": {
                "kind": "compare",
                "operator": "<=",
                "left": {
                    "kind": "manaValueOf",
                    "object": { "kind": "chosenTarget", "id": "targetPermanent" },
                },
                "right": { "kind": "colorsOfManaSpentToCastSource" },
            },
            "then": [{
                "kind": "exilePermanent",
                "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
            }],
            "else": [],
        }]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut EmeritusDecisionProvider,
    )
    .expect("the target is exiled when its mana value fits the paid color count");
    assert!(engine.permanent_position(&target.instance_id).is_none());
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == target.instance_id)
    );
}

#[test]
fn targeted_player_sacrifice_discard_life_and_controller_value_mutate_live_state() {
    let mut engine = test_engine(2);
    let victim = test_instance(
        "targeted-sacrifice-victim",
        test_definition("targeted-sacrifice-victim", "Creature"),
        "player-1",
    );
    engine.state.players[1].battlefield.push(victim.clone());
    let controller_hand_before = engine.state.players[0].hand.len();
    let target_hand_before = engine.state.players[1].hand.len();
    let controller_life_before = engine.state.players[0].life;
    let target_life_before = engine.state.players[1].life;
    let stack_object = StackObject {
        id: "stack:targeted-value-sequence".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "targeted-value-source",
            test_definition("targeted-value-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([
            {
                "kind": "sacrificePermanents",
                "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "count": { "kind": "integer", "value": 1 },
                "excludeSource": false,
            },
            {
                "kind": "discardCards",
                "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                "count": { "kind": "integer", "value": 1 },
            },
            {
                "kind": "loseLife",
                "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                "amount": { "kind": "integer", "value": 3 },
            },
            {
                "kind": "drawCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "count": { "kind": "integer", "value": 1 },
            },
            {
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 3 },
            },
        ]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the composed targeted sequence resolves");

    assert!(engine.permanent_position(&victim.instance_id).is_none());
    assert_eq!(engine.state.players[1].hand.len(), target_hand_before - 1);
    assert_eq!(engine.state.players[1].life, target_life_before - 3);
    assert_eq!(
        engine.state.players[0].hand.len(),
        controller_hand_before + 1
    );
    assert_eq!(engine.state.players[0].life, controller_life_before + 3);
}

#[test]
fn targeted_temporary_protection_affects_live_target_legality_for_the_turn() {
    let mut engine = test_engine(2);
    let protected = test_instance(
        "temporarily-protected",
        test_definition("temporarily-protected", "Creature - Cleric"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(protected.clone());
    let stack_object = StackObject {
        id: "stack:temporary-protection".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "protection-source",
            test_definition("protection-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: protected.instance_id.clone(),
            },
        )]),
    };
    engine
        .execute_effects(
            &json!([{
                "kind": "grantProtection",
                "object": { "kind": "chosenTarget", "id": "targetPermanent" },
                "from": ["creatures"],
                "duration": { "kind": "untilEndOfCurrentTurn" },
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("temporary protection resolves");

    let protected = &engine.state.players[0].battlefield[0];
    assert!(engine.permanent_is_protected_from_card(
        protected,
        &test_definition("opposing-creature", "Creature")
    ));
    assert!(!engine.permanent_is_protected_from_card(
        protected,
        &test_definition("opposing-spell", "Instant")
    ));
}

#[test]
fn damage_count_mill_binding_only_recovers_a_matching_milled_card() {
    let mut engine = test_engine(2);
    engine.state.players[0].library = vec![
        test_instance(
            "milled-noncreature-a",
            test_definition("milled-noncreature-a", "Instant"),
            "player-0",
        ),
        test_instance(
            "milled-creature",
            test_definition("milled-creature", "Creature"),
            "player-0",
        ),
        test_instance(
            "milled-noncreature-b",
            test_definition("milled-noncreature-b", "Sorcery"),
            "player-0",
        ),
    ];
    let hand_before = engine.state.players[0].hand.len();
    let stack_object = StackObject {
        id: "stack:damage-mill".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "damage-mill-source",
            test_definition("damage-mill-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::from([("damageAmount".to_string(), Value::from(3))]),
        targets: BTreeMap::new(),
    };
    let mut decisions = stack_object.decisions.clone();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([{
                "kind": "optionalAction",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "action": {
                    "kind": "mill",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "count": { "kind": "decisionResult", "decisionId": "damageAmount" },
                    "bind": "milledCards",
                },
                "onPerformed": [
                    {
                        "kind": "chooseCards",
                        "id": "milledCardForHand",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "from": { "kind": "boundObjects", "binding": "milledCards" },
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                        "minimum": { "kind": "integer", "value": 0 },
                        "maximum": { "kind": "integer", "value": 1 },
                    },
                    {
                        "kind": "moveCards",
                        "cards": { "kind": "decisionResult", "decisionId": "milledCardForHand" },
                        "to": {
                            "kind": "hand",
                            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        },
                    },
                ],
            }]),
            &stack_object,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("the optional mill and recovery sequence resolves");

    assert!(engine.state.players[0].library.is_empty());
    assert_eq!(engine.state.players[0].hand.len(), hand_before + 1);
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "milled-creature")
    );
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
}

#[test]
fn delayed_blink_rewards_source_only_when_returned_permanent_is_controlled_by_controller() {
    let mut engine = test_engine(2);
    let phelia_rule = no_lands_rules(
        "Phelia, Exuberant Shepherd",
        "Legendary Creature - Dog",
        Some("{1}{W}"),
        "Flash\nWhenever Phelia attacks, exile up to one other target nonland permanent. At the beginning of the next end step, return that card to the battlefield under its owner's control. If it entered under your control, put a +1/+1 counter on Phelia.",
    )
    .into_iter()
    .find(|rule| value_kind(rule) == Some("triggeredAbility"))
    .expect("Phelia has an attack trigger");
    let mut source_definition = test_definition("delayed-blink-source", "Creature");
    source_definition.name = "Phelia, Exuberant Shepherd".to_string();
    source_definition.rules = vec![phelia_rule.clone()];
    let source = test_instance("delayed-blink-source", source_definition, "player-0");
    let blinked = test_instance(
        "delayed-blink-target",
        test_definition("delayed-blink-target", "Artifact"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![source.clone(), blinked.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack_object = StackObject {
        id: "stack:delayed-blink".to_string(),
        controller: "player-0".to_string(),
        // The trigger carries the admitted source, including its incarnation.
        card: engine.state.players[0].battlefield[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: blinked.instance_id.clone(),
            },
        )]),
    };
    engine
        .execute_effects(
            &phelia_rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the permanent is exiled with a delayed source reward");
    assert!(engine.permanent_position(&blinked.instance_id).is_none());

    engine.enqueue_step_triggers("endStep");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the delayed return resolves");
    assert!(engine.permanent_position(&blinked.instance_id).is_some());
    let (source_player, source_index) = engine
        .permanent_position(&source.instance_id)
        .expect("the source remains on the battlefield");
    assert_eq!(
        engine.state.players[source_player].battlefield[source_index]
            .counters
            .get("+1/+1"),
        Some(&1)
    );
}

#[test]
fn optional_entry_discard_either_pays_from_hand_or_replaces_the_entry() {
    struct DeclineReplacement;
    impl DecisionProvider for DeclineReplacement {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Ok(0)
        }
    }
    struct PayReplacement;
    impl DecisionProvider for PayReplacement {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            request
                .options
                .len()
                .checked_sub(1)
                .ok_or_else(|| EngineError::new("replacement test has no option"))
        }
    }

    let replacement = json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "decisions": [{
            "id": "entryDiscard",
            "kind": "chooseCardForReplacement",
            "where": { "kind": "cardTypeContains", "value": "Land" },
            "minimum": { "kind": "integer", "value": 0 },
            "maximum": { "kind": "integer", "value": 1 },
        }],
        "replacement": [{
            "kind": "discardChosenCardOrReplaceEntry",
            "decisionId": "entryDiscard",
            "destination": "graveyard",
        }],
    });
    let stack_for = |instance_id: &str| {
        let mut definition = test_definition(instance_id, "Artifact");
        definition.rules = vec![replacement.clone()];
        StackObject {
            id: format!("stack:{instance_id}"),
            controller: "player-0".to_string(),
            card: test_instance(instance_id, definition, "player-0"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        }
    };

    let mut declined = test_engine(2);
    declined.state.stack.push(stack_for("declined-entry"));
    declined
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    declined
        .resolve_top_stack(&mut DeclineReplacement)
        .expect("declining the discard replaces entry with the graveyard");
    assert!(declined.permanent_position("declined-entry").is_none());
    assert!(
        declined.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "declined-entry")
    );

    let mut paid = test_engine(2);
    let hand_before = paid.state.players[0].hand.len();
    paid.state.stack.push(stack_for("paid-entry"));
    paid.admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    paid.resolve_top_stack(&mut PayReplacement)
        .expect("discarding a matching card allows entry");
    assert!(paid.permanent_position("paid-entry").is_some());
    assert_eq!(paid.state.players[0].hand.len(), hand_before - 1);
    assert_eq!(paid.state.players[0].graveyard.len(), 1);
}

struct KeepLegendDecisionProvider {
    instance_id: String,
}

impl DecisionProvider for KeepLegendDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some(&self.instance_id))
            .ok_or_else(|| EngineError::new("requested legendary permanent is unavailable"))
    }
}

#[test]
fn legend_rule_lets_the_controller_choose_one_and_moves_the_rest_to_graveyard() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("legend", "Legendary Creature - Human");
    definition.name = "Shared Legend".to_string();
    engine.state.players[0].battlefield = vec![
        test_instance("legend-a", definition.clone(), "player-0"),
        test_instance("legend-b", definition.clone(), "player-0"),
    ];
    engine.state.players[1].battlefield =
        vec![test_instance("opponent-legend", definition, "player-1")];
    let mut provider = KeepLegendDecisionProvider {
        instance_id: "legend-b".to_string(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .check_state_based_actions_with_provider(Some(&mut provider))
        .expect("legend-rule choice resolves");

    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        vec!["legend-b"]
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "legend-a")
    );
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "opponent-legend")
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "permanentToGraveyard"
            && event.card_instance_id.as_deref() == Some("legend-a")
            && event.detail["reason"] == "legendRule"
    }));
}

#[test]
fn tokens_reach_nonbattlefield_zones_before_ceasing_to_exist() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("token", "Creature - Construct");
    definition.is_token = true;
    engine.state.players[0].battlefield = vec![
        test_instance("grave-token", definition.clone(), "player-0"),
        test_instance("exile-token", definition.clone(), "player-0"),
        test_instance("hand-token", definition, "player-0"),
    ];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("grave-token", "sacrificed")
        .expect("token reaches graveyard");
    engine
        .exile_permanent("exile-token")
        .expect("token reaches exile");
    engine
        .return_permanent_to_hand("hand-token")
        .expect("token reaches hand");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "grave-token")
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "exile-token")
    );
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "hand-token")
    );

    engine.check_state_based_actions();

    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .all(|card| !card.definition.is_token)
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .all(|card| !card.definition.is_token)
    );
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| !card.definition.is_token)
    );
    for (instance_id, zone) in [
        ("grave-token", "graveyard"),
        ("exile-token", "exile"),
        ("hand-token", "hand"),
    ] {
        let ceased = engine
            .state
            .events
            .iter()
            .position(|event| {
                event.kind == "tokenCeasedToExist"
                    && event.card_instance_id.as_deref() == Some(instance_id)
                    && event.detail["zone"] == zone
            })
            .expect("token ceases in its destination zone");
        let changed_zone = engine
            .state
            .events
            .iter()
            .position(|event| {
                event.card_instance_id.as_deref() == Some(instance_id)
                    && matches!(
                        event.kind.as_str(),
                        "permanentToGraveyard" | "permanentExiled" | "permanentReturned"
                    )
            })
            .expect("token has a zone-change event");
        assert!(changed_zone < ceased);
    }
}

#[test]
fn training_anchor_opening_hand_is_chosen_from_published_pool() {
    let mut engine = test_engine(2);
    let mut provider = RandomAi::seeded(91);

    engine
        .run_opening_hand_selection(&mut provider, "player-0", 10)
        .expect("opening-hand selection");
    engine
        .configure_training_anchor("player-1", 12)
        .expect("training anchor");

    let learner = &engine.state.players[0];
    assert_eq!(learner.hand.len(), 7);
    assert_eq!(learner.library.len(), 5);
    assert_eq!(
        learner
            .hand
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        7
    );
    let anchor = &engine.state.players[1];
    assert!(anchor.hand.is_empty());
    assert_eq!(anchor.library.len(), 12);
    assert!(
        engine
            .state
            .game_pieces
            .iter()
            .any(|definition| definition.id == "training-anchor-opening-hand-n10")
    );
    assert!(
        engine
            .state
            .game_pieces
            .iter()
            .any(|definition| definition.id == "training-anchor-deadline-m12")
    );
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "openingHandCardSelected")
            .count(),
        7
    );
}

#[test]
fn deterministic_puzzle_can_configure_an_exact_opening_hand() {
    let mut engine = test_engine(2);
    engine.state.players[0].library.extend([
        test_instance(
            "combo-a-instance",
            test_definition("combo-a", "Sorcery"),
            "player-0",
        ),
        test_instance(
            "combo-b-instance",
            test_definition("combo-b", "Artifact"),
            "player-0",
        ),
    ]);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    engine
        .configure_fixed_opening_hand("player-0", &["combo-b".to_string(), "combo-a".to_string()])
        .expect("fixed opening hand");

    assert_eq!(
        engine.state.players[0]
            .hand
            .iter()
            .map(|card| card.definition.id.as_str())
            .collect::<Vec<_>>(),
        vec!["combo-b", "combo-a"]
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "fixedOpeningHandConfigured"
            && event.detail["definitionIds"] == json!(["combo-b", "combo-a"])
    }));
}

#[test]
fn compare_condition_reads_numeric_decision_results() {
    let engine = test_engine(2);
    let decisions = BTreeMap::from([("triggeringSpellManaSpent".to_string(), Value::from(5))]);
    assert!(engine.condition_value(
        &json!({
            "kind": "compare",
            "operator": ">=",
            "left": {
                "kind": "decisionResult",
                "decisionId": "triggeringSpellManaSpent",
            },
            "right": { "kind": "integer", "value": 5 },
        }),
        "player-0",
        &decisions,
    ));
}

fn training_setup() -> GameSetup {
    GameSetup {
        opening_hand_size: crate::game_rules::TRAINING_OPENING_HAND_SIZE,
        players: (0..2)
            .map(|player_index| PlayerDeck {
                cards: (0..40)
                    .map(|card_index| {
                        let mut card = test_definition(
                            &format!("training-{player_index}-{card_index}"),
                            "Artifact",
                        );
                        card.is_commander = card_index == 0;
                        card
                    })
                    .collect(),
                id: format!("training-player-{player_index}"),
                name: format!("Training Player {player_index}"),
                starting_life: 20,
            })
            .collect(),
        starting_player: 0,
    }
}

fn training2_setup() -> GameSetup {
    GameSetup {
        opening_hand_size: crate::game_rules::TRAINING2_OPENING_HAND_SIZE,
        players: (0..2)
            .map(|player_index| PlayerDeck {
                cards: (0..61)
                    .map(|card_index| {
                        let mut card = test_definition(
                            &format!("training2-{player_index}-{card_index}"),
                            if card_index == 0 {
                                "Legendary Creature"
                            } else {
                                "Artifact"
                            },
                        );
                        card.is_commander = card_index == 0;
                        card
                    })
                    .collect(),
                id: format!("training2-player-{player_index}"),
                name: format!("Training 2 Player {player_index}"),
                starting_life: 20,
            })
            .collect(),
        starting_player: 0,
    }
}

fn retained_card_ids(engine: &GameEngine, player_index: usize) -> BTreeSet<String> {
    engine.state.players[player_index]
        .library
        .iter()
        .chain(&engine.state.players[player_index].hand)
        .map(|card| card.instance_id.clone())
        .collect()
}

#[test]
fn training_mode_keeps_seeded_twenty_card_decks_and_draws_five() {
    let first = GameEngine::new_with_mode(training_setup(), 73, GameMode::Training).unwrap();
    let repeated = GameEngine::new_with_mode(training_setup(), 73, GameMode::Training).unwrap();
    let different = GameEngine::new_with_mode(training_setup(), 74, GameMode::Training).unwrap();

    for player in &first.state.players {
        assert_eq!(player.life, crate::game_rules::TRAINING_STARTING_LIFE);
        assert_eq!(player.hand.len(), 5);
        assert_eq!(player.library.len(), 15);
        assert!(player.command_zone.is_empty());
    }
    assert!(first.state.commanders.is_empty());
    assert_eq!(
        retained_card_ids(&first, 0),
        retained_card_ids(&repeated, 0)
    );
    assert_ne!(
        retained_card_ids(&first, 0),
        retained_card_ids(&different, 0)
    );
}

#[test]
fn training2_mode_keeps_commander_and_seeded_forty_card_libraries() {
    let first = GameEngine::new_with_mode(training2_setup(), 73, GameMode::Training2).unwrap();
    let repeated = GameEngine::new_with_mode(training2_setup(), 73, GameMode::Training2).unwrap();
    let different = GameEngine::new_with_mode(training2_setup(), 74, GameMode::Training2).unwrap();

    for player in &first.state.players {
        assert_eq!(player.life, crate::game_rules::TRAINING2_STARTING_LIFE);
        assert_eq!(player.hand.len(), 6);
        assert_eq!(player.library.len(), 34);
        assert_eq!(player.command_zone.len(), 1);
        assert!(player.command_zone[0].definition.is_commander);
    }
    assert_eq!(first.state.commanders.len(), 2);
    assert_eq!(
        retained_card_ids(&first, 0),
        retained_card_ids(&repeated, 0)
    );
    assert_ne!(
        retained_card_ids(&first, 0),
        retained_card_ids(&different, 0)
    );
}

struct AlwaysMulliganProvider;

impl DecisionProvider for AlwaysMulliganProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| action.kind == ActionKind::TakeMulligan)
            .or_else(|| {
                request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::KeepHand)
            })
            .ok_or_else(|| EngineError::new("mulligan test has no legal choice"))
    }
}

#[test]
fn maximum_mulligans_removes_the_fourth_mulligan_option() {
    let mut engine = GameEngine::new_with_mode(training_setup(), 73, GameMode::Training).unwrap();
    engine
        .run_mulligans(&mut AlwaysMulliganProvider, 3, Some(3))
        .unwrap();
    let mulligans_by_player = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "mulliganTaken")
        .fold(BTreeMap::<String, usize>::new(), |mut counts, event| {
            *counts
                .entry(event.player_id.clone().expect("mulligan has a player"))
                .or_default() += 1;
            counts
        });
    assert_eq!(
        mulligans_by_player.values().copied().collect::<Vec<_>>(),
        vec![3, 3]
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "openingHandKept")
            .all(|event| event.detail["mulligans"] == 3)
    );
}

#[test]
fn variable_entering_counters_use_the_cast_x_value() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("variable", "Creature - Shapeshifter");
    definition.rules.push(json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "replacement": [{
            "kind": "putEnteringCounters",
            "counter": "+1/+1",
            "count": { "kind": "decisionResult", "decisionId": "xValue" },
        }],
    }));
    let mut card = test_instance("variable-card", definition, "player-0");
    let mut provider = EmeritusDecisionProvider;

    engine
        .apply_enter_replacements_with_decisions(
            &mut card,
            &mut provider,
            &BTreeMap::from([("xValue".to_string(), Value::from(4))]),
        )
        .expect("X replacement resolves");

    assert_eq!(card.counters.get("+1/+1"), Some(&4));
}

#[test]
fn sunburst_counts_distinct_paid_colors_not_x_or_colorless_mana() {
    for (payments, expected) in [
        (json!([]), 0),
        (json!([{ "mana": ["C", "C"] }]), 0),
        (json!([{ "mana": ["U", "U"] }]), 1),
        (json!([{ "mana": ["U", "B", "C"] }]), 2),
        (
            json!([{ "mana": ["W", "U"] }, { "kind": "manaPaymentMetadata", "manaPoolSymbols": ["B", "R", "G", "U"] }]),
            5,
        ),
    ] {
        for type_line in ["Artifact", "Artifact Creature â€” Construct"] {
            let mut engine = test_engine(2);
            let mut definition = test_definition("sunburst", type_line);
            definition
                .rules
                .push(json!({ "kind": "keywordAbility", "ability": { "kind": "sunburst" } }));
            assert!(rule_is_executable(&definition.rules[0]));
            let mut card = test_instance("sunburst-card", definition, "player-0");
            engine
                .apply_enter_replacements_with_decisions(
                    &mut card,
                    &mut EmeritusDecisionProvider,
                    &BTreeMap::from([
                        ("xValue".to_string(), Value::from(9)),
                        ("manaPayment".to_string(), payments.clone()),
                    ]),
                )
                .unwrap();
            let counter = if type_line == "Artifact" {
                "charge"
            } else {
                "+1/+1"
            };
            assert_eq!(card.counters.get(counter).copied().unwrap_or(0), expected);
            assert_eq!(card.counters.len(), usize::from(expected > 0));
        }
    }
}

#[test]
fn sunburst_noncast_entry_gets_no_counters_and_multiple_instances_stack() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("sunburst", "Artifact");
    definition.rules =
        vec![json!({ "kind": "keywordAbility", "ability": { "kind": "sunburst" } }); 2];
    let mut card = test_instance("sunburst-card", definition, "player-0");
    engine
        .apply_enter_replacements(&mut card, &mut EmeritusDecisionProvider)
        .unwrap();
    assert!(card.counters.is_empty());
    engine
        .apply_enter_replacements_with_decisions(
            &mut card,
            &mut EmeritusDecisionProvider,
            &BTreeMap::from([("manaPayment".to_string(), json!([{ "mana": ["U", "B"] }]))]),
        )
        .unwrap();
    assert_eq!(card.counters.get("charge"), Some(&4));
}

#[test]
fn engineered_explosives_resolution_uses_sacrificed_sources_charge_counters() {
    let mut engine = test_engine(2);
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Engineered Explosives".to_string(), type_line: "Artifact".to_string(),
        mana_cost: Some("{X}".to_string()),
        oracle_text: Some("Sunburst (This artifact enters with a charge counter on it for each color of mana spent to cast it.)\n{2}, Sacrifice this artifact: Destroy each nonland permanent with mana value equal to the number of charge counters on this artifact.".to_string()),
        layout: None, faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("explosives", "Artifact");
    definition.mana_cost = "{X}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].hand = vec![test_instance("explosives", definition, "player-0")];
    engine.state.players[0].battlefield = vec![
        mana_source("island", "Basic Land â€” Island", "{U}", None),
        mana_source("swamp", "Basic Land â€” Swamp", "{B}", None),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get("xValue") == Some(&Value::from(2))
        })
        .expect("cast Explosives with X=2 using blue and black lands");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .unwrap();
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .unwrap();
    let (player, index) = engine.permanent_position("explosives").unwrap();
    assert_eq!(
        engine.state.players[player].battlefield[index]
            .counters
            .get("charge"),
        Some(&2)
    );
    for (id, type_line, cost) in [
        ("two", "Artifact", "{2}"),
        ("one", "Creature", "{1}"),
        ("land", "Land", "{2}"),
    ] {
        let mut definition = test_definition(id, type_line);
        definition.mana_cost = cost.to_string();
        let card = test_instance(id, definition, "player-1");
        engine.state.players[1].battlefield.push(card);
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("late fixture permanents are admitted");
    engine.state.players[0].mana_pool = floating_mana(&["C", "C"]);
    let activate = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("explosives")
        })
        .expect("pay 2 and sacrifice Explosives");
    engine
        .apply_priority_action(&activate, &mut EmeritusDecisionProvider)
        .unwrap();
    assert!(engine.permanent_position("explosives").is_none());
    let activation = engine.state.stack.last().unwrap();
    assert_eq!(activation.card.counters.get("charge"), Some(&2));
    assert_eq!(
        engine.runtime_numeric_expression(
            &json!({ "kind": "countCounters", "object": { "kind": "self" }, "counter": "charge" }),
            activation,
            &BTreeMap::new(),
            &BTreeMap::new(),
        ),
        Some(2)
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .unwrap();
    assert!(engine.permanent_position("two").is_none());
    assert!(engine.permanent_position("one").is_some());
    assert!(engine.permanent_position("land").is_some());
}

#[test]
fn entering_counter_arithmetic_uses_the_cast_x_value() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("arithmetic", "Creature - Plant Beast");
    definition.rules.push(json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "replacement": [{
            "kind": "putEnteringCounters",
            "counter": "stun",
            "count": {
                "kind": "subtract",
                "left": { "kind": "integer", "value": 3 },
                "right": { "kind": "decisionResult", "decisionId": "xValue" },
            },
        }],
    }));
    let mut card = test_instance("arithmetic-card", definition, "player-0");

    engine
        .apply_enter_replacements_with_decisions(
            &mut card,
            &mut EmeritusDecisionProvider,
            &BTreeMap::from([("xValue".to_string(), Value::from(1))]),
        )
        .expect("arithmetic replacement resolves");

    assert_eq!(card.counters.get("stun"), Some(&2));
}

#[test]
fn numeric_operations_compose_and_apply_explicit_rounding() {
    let engine = test_engine(2);
    let decisions = BTreeMap::from([("xValue".to_string(), Value::from(3))]);
    let expression = json!({
        "kind": "divide",
        "left": {
            "kind": "multiply",
            "left": {
                "kind": "add",
                "left": { "kind": "decisionResult", "decisionId": "xValue" },
                "right": { "kind": "integer", "value": 2 },
            },
            "right": { "kind": "integer", "value": 3 },
        },
        "right": { "kind": "integer", "value": 2 },
        "round": "up",
    });

    assert!(numeric_expression_supported(&expression));
    assert_eq!(
        engine.numeric_expression_with_source_and_decisions(
            &expression,
            "player-0",
            None,
            &decisions,
        ),
        Some(8)
    );
}

#[test]
fn broodguard_elite_warp_pays_x_and_exiles_at_the_next_end_step() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("broodguard-elite", "Creature - Insect Knight");
    definition.name = "Broodguard Elite".to_string();
    definition.mana_cost = "{X}{G}{G}".to_string();
    definition.rules = vec![
        json!({
            "kind": "replacementEffect",
            "source": { "kind": "self" },
            "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
            "replacement": [{
                "kind": "putEnteringCounters",
                "counter": "+1/+1",
                "count": { "kind": "decisionResult", "decisionId": "xValue" },
            }],
        }),
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "warp",
                "cost": { "kind": "payMana", "manaCost": "{X}{G}" },
            },
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("broodguard-elite", definition, "player-0")];
    engine.state.players[0].battlefield = vec![
        mana_source("forest-a", "Basic Land - Forest", "{G}", None),
        mana_source("forest-b", "Basic Land - Forest", "{G}", None),
        mana_source("forest-c", "Basic Land - Forest", "{G}", None),
    ];
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;

    let warp_cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("broodguard-elite")
                && action.decisions.get("useWarp") == Some(&Value::Bool(true))
                && action.decisions.get("xValue") == Some(&Value::from(2))
        })
        .expect("Broodguard Elite can be warped with X equal to two");
    assert_eq!(
        warp_cast.payment_sources.len(),
        3,
        "the Warp cost includes both X and its green mana"
    );

    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&warp_cast, &mut provider)
        .expect("Broodguard Elite is cast for its Warp cost");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Broodguard Elite resolves");

    let broodguard = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "broodguard-elite")
        .expect("Broodguard Elite enters the battlefield");
    assert_eq!(broodguard.counters.get("+1/+1"), Some(&2));
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("warpExileAtEndStep")
            && modifier["cardInstanceId"] == "broodguard-elite"
    }));

    engine
        .process_end_step_warp()
        .expect("the shared Warp end-step rule resolves");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "broodguard-elite")
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "broodguard-elite")
    );
    assert!(engine.state.permissions.iter().any(|permission| {
        value_kind(permission) == Some("warpPermission")
            && permission["cardInstanceId"] == "broodguard-elite"
            && permission["playerId"] == "player-0"
    }));
}

#[test]
fn created_token_binding_can_receive_a_mandatory_source_attachment() {
    let mut engine = test_engine(2);
    let equipment = test_instance(
        "dwarven-shortsword",
        test_definition("dwarven-shortsword", "Artifact - Equipment"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(equipment.clone());
    let stack_object = StackObject {
        id: "stack:create-and-attach".to_string(),
        controller: "player-0".to_string(),
        card: equipment,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([
        {
            "kind": "createTokens",
            "controller": { "kind": "abilityController" },
            "quantity": { "kind": "integer", "value": 1 },
            "token": {
                "colors": ["red"],
                "types": ["Creature"],
                "subtypes": ["Dwarf"],
                "power": 2,
                "toughness": 2,
                "abilities": [],
            },
            "bind": "createdTokens",
        },
        {
            "kind": "attachPermanent",
            "attachment": { "kind": "self" },
            "to": { "kind": "boundObjects", "binding": "createdTokens" },
        },
    ]);

    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the token is created before the mandatory attachment resolves");

    let equipment = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "dwarven-shortsword")
        .expect("the Equipment remains on the battlefield");
    let attached_to = equipment
        .attached_to
        .as_deref()
        .expect("the Equipment is attached to the created token");
    let token = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == attached_to)
        .expect("the bound token exists");
    assert!(has_card_type_name(&token.definition.type_line, "Dwarf"));
}

#[test]
fn created_equipment_token_applies_its_embedded_static_ability() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "equipped-creature",
        test_definition("equipped-creature", "Creature - Soldier"),
        "player-0",
    ));
    let source = test_instance(
        "iron-hills-blacksmith",
        test_definition("iron-hills-blacksmith", "Creature - Dwarf"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(source.clone());
    let static_rule = json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": {
                "kind": "attachedPermanent",
                "attachment": { "kind": "self" },
            },
            "power": { "kind": "integer", "value": 1 },
            "toughness": { "kind": "integer", "value": 0 },
        }],
    });
    let equip_rule = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "equip",
            "costs": [{ "kind": "payMana", "manaCost": "{2}" }],
        },
    });
    let effect = json!({
        "kind": "createTokens",
        "controller": { "kind": "abilityController" },
        "quantity": { "kind": "integer", "value": 1 },
        "token": {
            "name": "Axe",
            "colors": [],
            "types": ["Artifact"],
            "subtypes": ["Equipment"],
            "power": 0,
            "toughness": 0,
            "abilities": [static_rule, equip_rule],
        },
    });
    let stack_object = StackObject {
        id: "stack:create-axe".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the Equipment token is created");
    let axe_index = engine.state.players[0]
        .battlefield
        .iter()
        .position(|permanent| permanent.definition.name == "Axe")
        .expect("the Axe token exists");
    assert_eq!(
        engine.state.players[0].battlefield[axe_index]
            .definition
            .type_line,
        "Artifact - Equipment"
    );
    assert!(
        engine.state.players[0].battlefield[axe_index]
            .definition
            .rules
            .iter()
            .all(rule_is_executable)
    );
    engine.state.players[0].battlefield[axe_index].attached_to =
        Some("equipped-creature".to_string());
    let creature = &engine.state.players[0].battlefield[0];
    assert_eq!(engine.current_power(creature), 3);
}

#[test]
fn kicked_owned_targets_expand_and_delayed_effect_uses_only_returned_cards() {
    let mut engine = test_engine(2);
    for index in 0..2 {
        engine.state.players[0].battlefield.push(test_instance(
            &format!("owned-{index}"),
            test_definition(&format!("owned-{index}"), "Creature - Test"),
            "player-0",
        ));
    }
    let mut stolen_owned = test_instance(
        "owned-by-caster-controlled-by-opponent",
        test_definition("owned-by-caster-controlled-by-opponent", "Creature - Test"),
        "player-0",
    );
    stolen_owned.controller = "player-1".to_string();
    engine.state.players[1].battlefield.push(stolen_owned);
    let mut borrowed = test_instance(
        "opponent-owned-controlled-by-caster",
        test_definition("opponent-owned-controlled-by-caster", "Creature - Test"),
        "player-1",
    );
    borrowed.controller = "player-0".to_string();
    engine.state.players[0].battlefield.push(borrowed);

    let kicked = json!({ "kind": "wasKicked", "spell": { "kind": "self" } });
    let conditional = |if_true: Value, if_false: Value| {
        json!({
            "kind": "conditionalValue",
            "condition": kicked.clone(),
            "ifTrue": if_true,
            "ifFalse": if_false,
        })
    };
    let rule = json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetPermanents",
                "minimum": conditional(json!({ "kind": "integer", "value": 0 }), json!({ "kind": "integer", "value": 1 })),
                "maximum": conditional(
                    json!({
                        "kind": "countPermanents",
                        "player": { "kind": "abilityController" },
                        "allPlayers": true,
                        "ownership": "owned",
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    }),
                    json!({ "kind": "integer", "value": 1 }),
                ),
                "candidates": {
                    "kind": "permanents",
                    "ownership": "owned",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [],
    });
    let mut spell = test_definition("eagles-coming", "Sorcery");
    spell.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "kicker",
                "cost": { "kind": "payMana", "manaCost": "{1}{W}" },
                "repeatable": false,
            },
        }),
        rule,
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_card(&spell, "player-0")
        .expect("conditional owned target declarations are executable");
    let not_kicked = declarations
        .iter()
        .filter(|declaration| declaration.decisions["kicked"] == false)
        .collect::<Vec<_>>();
    assert!(!not_kicked.is_empty());
    assert!(
        not_kicked
            .iter()
            .all(|declaration| declaration.targets.len() == 1)
    );
    let kicked = declarations
        .iter()
        .filter(|declaration| declaration.decisions["kicked"] == true)
        .collect::<Vec<_>>();
    assert!(
        kicked
            .iter()
            .any(|declaration| declaration.targets.is_empty())
    );
    assert!(
        kicked
            .iter()
            .any(|declaration| declaration.targets.len() == 3)
    );
    assert!(declarations.iter().all(|declaration| {
        declaration.targets.values().all(|target| match target {
            TargetRef::Permanent { instance_id } => {
                instance_id != "opponent-owned-controlled-by-caster"
            }
            _ => false,
        })
    }));

    let source = test_instance("eagles-coming", spell, "player-0");
    let mut stack_object = StackObject {
        id: "stack:kicked-return".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::from([("kicked".to_string(), Value::Bool(true))]),
        targets: BTreeMap::from([
            (
                "targetPermanents:0".to_string(),
                TargetRef::Permanent {
                    instance_id: "owned-0".to_string(),
                },
            ),
            (
                "targetPermanents:1".to_string(),
                TargetRef::Permanent {
                    instance_id: "owned-1".to_string(),
                },
            ),
            (
                "targetPermanents:2".to_string(),
                TargetRef::Permanent {
                    instance_id: "owned-by-caster-controlled-by-opponent".to_string(),
                },
            ),
        ]),
    };
    designate_fixture_targets(&engine, &mut stack_object);
    engine
        .move_permanent_to_graveyard("owned-1", "destroyed")
        .expect("one target becomes illegal before resolution");
    let effects = json!([
        {
            "kind": "returnToOwnersHand",
            "object": { "kind": "chosenTargets", "id": "targetPermanents" },
            "bind": "returnedPermanents",
        },
        {
            "kind": "installDelayedStepTrigger",
            "step": "upkeep",
            "controller": { "kind": "abilityController" },
            "effects": [{
                "kind": "createTokens",
                "controller": { "kind": "abilityController" },
                "quantity": {
                    "kind": "countObjects",
                    "objects": { "kind": "boundObjects", "binding": "returnedPermanents" },
                },
                "token": { "kind": "namedToken", "name": "Treasure" },
            }],
        },
    ]);
    execute_designated_effects(
        &mut engine,
        &effects,
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("returns bind into the delayed trigger");
    let delayed = engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| value_kind(modifier) == Some("delayedStepTrigger"))
        .expect("the next-upkeep trigger is installed");
    assert_eq!(delayed["effects"][0]["quantity"]["value"], 2);
}

#[test]
fn chosen_name_activation_tax_changes_opponent_nonmana_payment() {
    let mut engine = test_engine(2);
    let stored_name = json!({
        "kind": "storedDecision",
        "object": { "kind": "self" },
        "decisionId": "chosenCardName",
    });
    let mut tax_definition = test_definition("tax-source", "Creature - Advisor");
    tax_definition.rules = vec![
        json!({
            "kind": "storedDecisionValue",
            "decisionId": "chosenCardName",
            "value": "Named Device",
        }),
        json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{
                "kind": "additionalActivationCost",
                "players": {
                    "kind": "opponentsOf",
                    "player": { "kind": "abilityController" },
                },
                "abilities": {
                    "kind": "activatedAbilities",
                    "sourceWhere": { "kind": "nameEquals", "value": stored_name },
                    "where": { "kind": "not", "operand": { "kind": "isManaAbility" } },
                },
                "cost": { "kind": "payMana", "manaCost": "{2}" },
            }],
        }),
    ];
    engine.state.players[0].battlefield.push(test_instance(
        "tax-source",
        tax_definition,
        "player-0",
    ));

    let mut device_definition = test_definition("named-device", "Artifact");
    device_definition.name = "Named Device".to_string();
    device_definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "payMana", "manaCost": "{1}" }],
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "abilityController" },
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let mut opponent_battlefield =
        vec![test_instance("named-device", device_definition, "player-1")];
    for index in 0..3 {
        let mut land = mana_source(
            &format!("opponent-land-{index}"),
            "Basic Land - Plains",
            "{W}",
            None,
        );
        land.owner = "player-1".to_string();
        land.controller = "player-1".to_string();
        opponent_battlefield.push(land);
    }
    engine.state.players[1].battlefield = opponent_battlefield;
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;

    let activation = engine
        .legal_priority_actions(1)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("named-device")
        })
        .expect("the opponent can pay the taxed nonmana activation");
    assert_eq!(activation.payment_sources.len(), 3);
}

#[test]
fn graveyard_entry_event_and_optional_discard_draw_mutate_live_state() {
    let mut engine = test_engine(2);
    let mut source_definition = test_definition("graveyard-engine", "Creature - Dragon");
    source_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "enterBattlefield",
            "object": { "kind": "self" },
            "fromZone": "graveyard",
        },
        "effects": [{
            "kind": "optionalAction",
            "player": { "kind": "abilityController" },
            "action": {
                "kind": "discardHand",
                "player": { "kind": "abilityController" },
            },
            "onPerformed": [{
                "kind": "drawCards",
                "player": { "kind": "abilityController" },
                "count": { "kind": "integer", "value": 3 },
            }],
        }],
    })];
    let source = test_instance("graveyard-engine", source_definition, "player-0");
    engine.state.players[0].graveyard = vec![source.clone()];
    engine.state.players[0].hand = vec![
        test_instance(
            "old-hand-a",
            test_definition("old-hand-a", "Instant"),
            "player-0",
        ),
        test_instance(
            "old-hand-b",
            test_definition("old-hand-b", "Land"),
            "player-0",
        ),
    ];
    engine.state.players[0].library = (0..3)
        .map(|index| {
            test_instance(
                &format!("new-hand-{index}"),
                test_definition(&format!("new-hand-{index}"), "Sorcery"),
                "player-0",
            )
        })
        .collect();
    let stack_object = StackObject {
        id: "stack:return-from-graveyard".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "returnAbilitySourceFromGraveyard",
        "tapped": false,
        "grantKeywords": [],
        "exileAtNextEndStep": false,
        "exileIfLeavesBattlefield": false,
    });
    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the source returns from the graveyard");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut provider)
        .expect("the zone-specific optional trigger resolves");

    assert!(engine.permanent_position("graveyard-engine").is_some());
    assert_eq!(engine.state.players[0].hand.len(), 3);
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "old-hand-a")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "old-hand-b")
    );
}

#[test]
fn wither_damage_places_minus_counters_instead_of_marking_creature_damage() {
    let mut engine = test_engine(2);
    let mut source_definition = test_definition("wither-source", "Creature - Test");
    source_definition.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "wither" },
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "wither-source",
        source_definition,
        "player-0",
    ));
    engine.state.players[1].battlefield.push(test_instance(
        "wither-target",
        test_definition("wither-target", "Creature - Test"),
        "player-1",
    ));

    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "wither-target".to_string(),
            },
            2,
            "wither-source",
        )
        .expect("wither damage resolves");

    let target = &engine.state.players[1].battlefield[0];
    assert_eq!(target.counters.get("-1/-1"), Some(&2));
    assert_eq!(target.damage_marked, 0);
}

#[test]
fn fear_and_flying_only_block_restrictions_are_enforced() {
    let mut engine = test_engine(2);
    let keyword_creature = |id: &str, keyword: &str, mana_cost: &str, type_line: &str| {
        let mut definition = test_definition(id, type_line);
        definition.mana_cost = mana_cost.to_string();
        definition.rules.push(json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": keyword },
        }));
        test_instance(id, definition, "player-0")
    };
    let feared = keyword_creature("feared", "fear", "{2}{B}", "Creature - Horror");
    let white_blocker = keyword_creature("white", "vigilance", "{W}", "Creature - Soldier");
    let black_blocker = keyword_creature("black", "vigilance", "{B}", "Creature - Zombie");
    let artifact_blocker =
        keyword_creature("artifact", "vigilance", "{2}", "Artifact Creature - Golem");

    assert!(!engine.can_block(&white_blocker, &feared));
    assert!(engine.can_block(&black_blocker, &feared));
    assert!(engine.can_block(&artifact_blocker, &feared));

    let mut sky_blocker = keyword_creature("sky-blocker", "flying", "{1}{U}", "Creature - Bird");
    sky_blocker.definition.rules.push(json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "blockRestriction",
            "attackers": {
                "kind": "permanents",
                "where": {
                    "kind": "and",
                    "operands": [
                        { "kind": "cardTypeContains", "value": "Creature" },
                        {
                            "kind": "not",
                            "operand": { "kind": "hasKeyword", "value": "flying" },
                        },
                    ],
                },
            },
            "blockers": { "kind": "self" },
        }],
    }));
    let ground_attacker = keyword_creature("ground", "haste", "{R}", "Creature - Goblin");
    let flying_attacker = keyword_creature("flyer", "flying", "{U}", "Creature - Bird");
    // The restriction is a static ability that functions on the battlefield
    // (CR 113.6), where a blocking creature is (CR 509.1a).
    engine.state.players[0]
        .battlefield
        .push(sky_blocker.clone());
    assert!(!engine.can_block(&sky_blocker, &ground_attacker));
    assert!(engine.can_block(&sky_blocker, &flying_attacker));

    let swampwalker = keyword_creature("swampwalker", "swampwalk", "{2}{B}", "Creature - Zombie");
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: swampwalker.instance_id.clone(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
    assert!(engine.can_block(&white_blocker, &swampwalker));
    engine.state.players[1].battlefield.push(test_instance(
        "defending-swamp",
        test_definition("defending-swamp", "Basic Land - Swamp"),
        "player-1",
    ));
    assert!(!engine.can_block(&white_blocker, &swampwalker));
}

#[test]
fn horsemanship_intimidate_and_skulk_block_restrictions_are_enforced() {
    let engine = test_engine(2);
    let keyword_creature =
        |id: &str, keyword: &str, mana_cost: &str, power: &str, type_line: &str| {
            let mut definition = test_definition(id, type_line);
            definition.mana_cost = mana_cost.to_string();
            definition.power = Some(power.to_string());
            definition.rules.push(json!({
                "kind": "keywordAbility",
                "source": { "kind": "self" },
                "ability": { "kind": keyword },
            }));
            test_instance(id, definition, "player-0")
        };

    let rider = keyword_creature(
        "rider",
        "horsemanship",
        "{2}{W}",
        "2",
        "Creature - Human Soldier",
    );
    let foot_soldier = keyword_creature(
        "foot-soldier",
        "vigilance",
        "{W}",
        "2",
        "Creature - Human Soldier",
    );
    let other_rider = keyword_creature(
        "other-rider",
        "horsemanship",
        "{2}{U}",
        "2",
        "Creature - Human Soldier",
    );
    assert!(!engine.can_block(&foot_soldier, &rider));
    assert!(engine.can_block(&other_rider, &rider));

    let intimidating = keyword_creature(
        "intimidating",
        "intimidate",
        "{2}{B}",
        "2",
        "Creature - Horror",
    );
    let black_blocker = keyword_creature(
        "black-blocker",
        "vigilance",
        "{B}",
        "2",
        "Creature - Zombie",
    );
    let white_blocker = keyword_creature(
        "white-blocker",
        "vigilance",
        "{W}",
        "2",
        "Creature - Soldier",
    );
    let artifact_blocker = keyword_creature(
        "artifact-blocker",
        "vigilance",
        "{3}",
        "2",
        "Artifact Creature - Golem",
    );
    assert!(engine.can_block(&black_blocker, &intimidating));
    assert!(!engine.can_block(&white_blocker, &intimidating));
    assert!(engine.can_block(&artifact_blocker, &intimidating));

    let skulk = keyword_creature("skulk", "skulk", "{1}{U}", "2", "Creature - Rogue");
    let small_blocker =
        keyword_creature("small-blocker", "vigilance", "{U}", "2", "Creature - Rogue");
    let large_blocker = keyword_creature(
        "large-blocker",
        "vigilance",
        "{3}{G}",
        "3",
        "Creature - Beast",
    );
    assert!(engine.can_block(&small_blocker, &skulk));
    assert!(!engine.can_block(&large_blocker, &skulk));
}

#[test]
fn infect_deals_poison_to_players_and_minus_counters_to_creatures() {
    let mut engine = test_engine(2);
    let mut infect_definition = test_definition("infecter", "Creature - Phyrexian");
    infect_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "infect" },
    }));
    engine.state.players[0].battlefield =
        vec![test_instance("infecter", infect_definition, "player-0")];
    let target = test_instance(
        "infect-target",
        test_definition("infect-target", "Creature - Test"),
        "player-1",
    );
    engine.state.players[1].battlefield = vec![target];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .deal_damage_amount_with_kind(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            4,
            "infecter",
            true,
        )
        .expect("infect damages player");
    assert_eq!(engine.state.players[1].life, 20);
    assert_eq!(engine.state.players[1].counters.get("poison"), Some(&4));

    engine
        .deal_damage_amount_with_kind(
            TargetRef::Permanent {
                instance_id: "infect-target".to_string(),
            },
            2,
            "infecter",
            true,
        )
        .expect("infect damages creature");
    assert_eq!(
        engine.state.players[1].battlefield[0].counters.get("-1/-1"),
        Some(&2)
    );
    assert_eq!(engine.state.players[1].battlefield[0].damage_marked, 0);

    engine
        .deal_damage_amount_with_kind(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            6,
            "infecter",
            true,
        )
        .expect("lethal infect damages player");
    engine.check_state_based_actions();
    assert!(engine.state.players[1].has_lost);
    assert_eq!(
        engine.state.outcome.as_ref().map(|outcome| &outcome.reason),
        Some(&GameEndReason::Poison)
    );
}

#[test]
fn toxic_adds_fixed_poison_only_after_combat_damage_to_a_player() {
    let mut engine = test_engine(2);
    let mut toxic_definition = test_definition("toxic-source", "Creature - Phyrexian");
    toxic_definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "toxic", "count": { "kind": "integer", "value": 3 } },
    }));
    engine.state.players[0].battlefield =
        vec![test_instance("toxic-source", toxic_definition, "player-0")];

    engine
        .deal_damage_amount_with_kind(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            2,
            "toxic-source",
            true,
        )
        .expect("combat damage resolves");
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[1].counters.get("poison"), Some(&3));

    engine
        .deal_damage_amount_with_kind(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            1,
            "toxic-source",
            false,
        )
        .expect("noncombat damage resolves");
    assert_eq!(engine.state.players[1].life, 17);
    assert_eq!(engine.state.players[1].counters.get("poison"), Some(&3));
}

#[test]
fn generic_reflexive_trigger_freezes_bound_numeric_values_on_the_stack() {
    let mut engine = test_engine(2);
    let mut discarded_definition = test_definition("discarded-five", "Sorcery");
    discarded_definition.mana_cost = "{4}{R}".to_string();
    engine.state.players[0].graveyard.push(test_instance(
        "discarded-five",
        discarded_definition,
        "player-0",
    ));
    let source = test_instance(
        "reflexive-source",
        test_definition("reflexive-source", "Sorcery"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:source".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effect = json!({
        "kind": "createReflexiveTrigger",
        "source": { "kind": "self" },
        "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
        "effects": [{
            "kind": "dealDamage",
            "source": { "kind": "self" },
            "amount": {
                "kind": "maximumManaValue",
                "collection": { "kind": "boundObjects", "binding": "discardedCards" },
                "variableManaSymbolsEqual": 0,
            },
            "recipient": {
                "kind": "eachPermanent",
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
        }],
    });
    assert!(effect_supported(&effect));
    let mut bindings = BTreeMap::from([(
        "discardedCards".to_string(),
        RuntimeBinding::Objects(vec!["discarded-five".to_string()]),
    )]);

    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("reflexive trigger is created");

    let reflexive = engine.state.stack.last().expect("trigger is on the stack");
    assert_eq!(reflexive.ability_kind.as_deref(), Some("triggeredAbility"));
    assert_eq!(
        reflexive.ability_rule.as_ref().expect("trigger has a rule")["effects"][0]["amount"],
        json!({ "kind": "integer", "value": 5 })
    );
}

#[test]
fn bound_discard_action_feeds_a_reflexive_trigger() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "discard-source",
        test_definition("discard-source", "Sorcery"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:discard-source".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine.state.players[0].hand.clear();
    for (id, cost) in [("discard-three", "{2}{R}"), ("discard-five", "{4}{R}")] {
        let mut definition = test_definition(id, "Sorcery");
        definition.mana_cost = cost.to_string();
        engine.state.players[0]
            .hand
            .push(test_instance(id, definition, "player-0"));
    }
    let effect = json!({
        "kind": "optionalAction",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        "action": {
            "kind": "discardCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": 2,
            "bind": "discardedCards",
        },
        "onPerformed": [{
            "kind": "createReflexiveTrigger",
            "source": { "kind": "self" },
            "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            "effects": [{
                "kind": "dealDamage",
                "source": { "kind": "self" },
                "amount": {
                    "kind": "maximumManaValue",
                    "collection": { "kind": "boundObjects", "binding": "discardedCards" },
                    "variableManaSymbolsEqual": 0,
                },
                "recipient": {
                    "kind": "eachPermanent",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        }],
    });
    assert!(effect_supported(&effect));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("optional discard and its reflexive trigger resolve");

    assert!(engine.state.players[0].hand.is_empty());
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .expect("reflexive trigger")
            .ability_rule
            .as_ref()
            .expect("trigger rule")["effects"][0]["amount"],
        json!({ "kind": "integer", "value": 5 })
    );
}

#[test]
fn top_matching_graveyard_card_is_exiled_as_an_activated_cost() {
    let mut engine = test_engine(2);
    let mut regenerator = test_definition("regenerator", "Creature - Zombie");
    regenerator.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "exileTopMatchingGraveyardCard",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        }],
        "effects": [{
            "kind": "installRegenerationShield",
            "object": { "kind": "self" },
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("regenerator", regenerator, "player-0")];
    engine.state.players[0].graveyard = vec![
        test_instance(
            "older-creature",
            test_definition("older-creature", "Creature - Zombie"),
            "player-0",
        ),
        test_instance(
            "intervening-spell",
            test_definition("intervening-spell", "Sorcery"),
            "player-0",
        ),
        test_instance(
            "top-creature",
            test_definition("top-creature", "Creature - Zombie"),
            "player-0",
        ),
    ];

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("regenerator")
        })
        .expect("regeneration can be activated while a matching card exists");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("graveyard-card cost is paid");

    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "top-creature")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "older-creature")
    );
}

#[test]
fn casting_discard_cost_moves_the_declared_hand_card_to_graveyard() {
    let mut engine = test_engine(2);
    let mut spell_definition = test_definition("costly-spell", "Sorcery");
    spell_definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "discardCost1",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": { "kind": "hand", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
                    "where": null,
                },
            }],
            "additionalCosts": [{
                "kind": "discardCard",
                "card": { "kind": "chosenTarget", "id": "discardCost1" },
            }],
        },
        "effects": [],
    })];
    engine.state.players[0].hand = vec![
        test_instance("costly-spell", spell_definition.clone(), "player-0"),
        test_instance(
            "discarded-card",
            test_definition("discarded-card", "Creature - Test"),
            "player-0",
        ),
    ];
    let action = LegalAction {
        id: "cast:costly-spell".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast costly spell".to_string(),
        card_instance_id: Some("costly-spell".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "discardCost1".to_string(),
            TargetRef::Card {
                instance_id: "discarded-card".to_string(),
            },
        )]),
        target_order: vec!["discardCost1".to_string()],
        attacker_id: None,
        blocker_id: None,
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_casting_discard_costs(&action, &spell_definition, None)
        .expect("additional discard cost is paid");

    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "discarded-card")
    );
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| card.instance_id != "discarded-card")
    );
}

#[test]
fn parsed_unnamed_counter_cost_offers_each_payable_source_counter_kind() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Counter Shifter".to_string(),
        type_line: "Creature - Wizard".to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some("Remove a counter from this creature: You gain 1 life.".to_string()),
        layout: None,
        faces: Vec::new(),
    });
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect::<Vec<_>>();
    assert_eq!(rules.len(), 1);
    assert!(rule_is_executable(&rules[0]));

    let mut source_definition = test_definition("counter-shifter", "Creature - Wizard");
    source_definition.rules = rules;
    let mut source = test_instance("counter-shifter", source_definition, "player-0");
    source.counters.insert("charge".to_string(), 1);
    source.counters.insert("quest".to_string(), 2);
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].battlefield = vec![source];

    let actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("counter-shifter")
        })
        .collect::<Vec<_>>();
    assert!(actions.iter().any(|action| {
        action.decisions["activationCostCounter0"] == Value::String("charge".to_string())
    }));
    assert!(actions.iter().any(|action| {
        action.decisions["activationCostCounter0"] == Value::String("quest".to_string())
    }));

    let remove_charge = actions
        .into_iter()
        .find(|action| {
            action.decisions["activationCostCounter0"] == Value::String("charge".to_string())
        })
        .expect("the charge-counter payment is available");
    engine
        .apply_priority_action(&remove_charge, &mut RandomAi::seeded(4))
        .expect("the selected counter is removed as an activation cost");
    let source = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "counter-shifter")
        .expect("the activated source remains on the battlefield");
    assert_eq!(source.counters.get("charge"), Some(&0));
    assert_eq!(source.counters.get("quest"), Some(&2));
}

#[test]
fn opening_hand_metrics_are_recorded_once_with_land_count() {
    let mut engine = test_engine(2);

    engine.record_opening_hands();
    engine.record_opening_hands();

    let events = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "openingHandFinalized")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event.detail["handSize"] == 7));
    assert!(events.iter().all(|event| event.detail["landCount"] == 7));
}

#[test]
fn attack_outcome_marks_only_empty_combat_trades_as_suicidal() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::CombatDamage;
    let combat_event_start = engine.state.events.len();
    engine.record_event(
        "damageDealt",
        None,
        Some("attacker".to_string()),
        json!({
            "amount": 4,
            "combat": true,
            "source": "blocker",
        }),
    );
    engine.record_event(
        "permanentDied",
        Some("player-0".to_string()),
        Some("attacker".to_string()),
        json!({ "reason": "lethalDamage" }),
    );
    let attacks = BTreeMap::from([(
        "attacker".to_string(),
        AttackAssignment {
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        },
    )]);
    let blocks = BTreeMap::from([("attacker".to_string(), vec!["blocker".to_string()])]);

    engine.record_attack_outcomes(&attacks, &blocks, combat_event_start);

    let outcome = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "attackResolved")
        .expect("attack outcome is recorded");
    assert_eq!(outcome.detail["blocked"], true);
    assert_eq!(outcome.detail["attackerDied"], true);
    assert_eq!(outcome.detail["blockersDied"], 0);
    assert_eq!(outcome.detail["playerDamage"], false);
    assert_eq!(outcome.detail["suicidal"], true);
}

#[test]
fn repeated_priority_choice_is_replaced_by_pass() {
    let mut engine = test_engine(2);
    let mut source = test_definition("repeatable-source", "Artifact");
    source.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "abilitySource" },
            },
            "amount": { "kind": "integer", "value": 0 },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("repeatable-source", source, "player-0")];

    engine
        .run_priority_window(&mut RepeatingPriorityDecisionProvider)
        .expect("the repeated no-progress action is replaced by pass");

    assert!(engine.state.events.iter().any(|event| {
        event.kind == "decisionLoopAvoided"
            && event.detail["replacementActionId"]
                .as_str()
                .is_some_and(|action_id| action_id.starts_with("pass:"))
    }));
}

#[test]
fn repeated_priority_action_uses_the_chosen_iteration_count() {
    let mut engine = test_engine(2);
    let mut source = test_definition("counted-loop-source", "Artifact");
    source.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "abilitySource" },
            },
            "amount": { "kind": "integer", "value": 0 },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("counted-loop-source", source, "player-0")];
    let mut provider = CountedLoopDecisionProvider::default();

    engine
        .run_priority_window(&mut provider)
        .expect("the selected finite loop count exits through priority pass");

    assert_eq!(provider.number_requests, 1);
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "activatedAbilityPutOnStack")
            .count(),
        4
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "loopIterationCountChosen" && event.detail["iterations"] == 3
    }));
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "decisionLoopAvoided"
            && event.detail["replacementActionId"]
                .as_str()
                .is_some_and(|action_id| action_id.starts_with("pass:"))
    }));
}

#[test]
fn recurrent_free_cast_with_draw_and_life_loss_uses_a_bounded_loop_count() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;

    let mut aluren = test_definition("aluren", "Enchantment");
    aluren.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "castingPermission",
            "players": { "kind": "eachPlayer" },
            "sourceZone": "hand",
            "where": {
                "kind": "and",
                "operands": [
                    { "kind": "cardTypeContains", "value": "Creature" },
                    {
                        "kind": "compare",
                        "operator": "<=",
                        "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                        "right": { "kind": "integer", "value": 3 }
                    }
                ]
            },
            "withoutPayingManaCost": true,
            "asThoughFlash": true
        }]
    })];
    engine.state.players[0]
        .battlefield
        .push(test_instance("aluren", aluren, "player-0"));

    let mut acererak = test_definition(
        "acererak-progress-loop",
        "Legendary Creature - Zombie Wizard",
    );
    acererak.name = "Acererak the Archlich".to_string();
    acererak.mana_cost = "{2}{B}".to_string();
    acererak.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [
            { "kind": "returnToOwnersHand", "object": { "kind": "self" } },
            {
                "kind": "drawCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "count": { "kind": "integer", "value": 1 }
            },
            {
                "kind": "loseLife",
                "player": {
                    "kind": "opponentsOf",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } }
                },
                "amount": { "kind": "integer", "value": 1 }
            }
        ]
    })];
    engine.state.players[0].hand = vec![test_instance(
        "acererak-progress-loop",
        acererak,
        "player-0",
    )];
    let library_before = engine.state.players[0].library.len();
    let mut provider = CountedCastLoopDecisionProvider::default();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .run_priority_window(&mut provider)
        .expect("the changing Acererak-style loop uses the chosen bounded count");

    let spell_cast_count = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "spellCast")
        .count();
    assert_eq!(
        (provider.number_requests, spell_cast_count),
        (1, 4),
        "hand={:?}, battlefield={:?}, library={}, opposing_life={}",
        engine.state.players[0]
            .hand
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        engine.state.players[0]
            .battlefield
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        engine.state.players[0].library.len(),
        engine.state.players[1].life,
    );
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "spellCast")
            .count(),
        4
    );
    assert_eq!(engine.state.players[0].library.len(), library_before - 4);
    assert_eq!(engine.state.players[1].life, 16);
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "loopIterationCountChosen"
            && event.detail["iterations"] == 3
            && event.detail["loopKind"] == "boundedProgressLoop"
            && event.detail["stateNonDepleting"] == false
            && event.detail["iterationsAreExecuted"] == true
    }));
}

#[test]
fn repeated_action_that_consumes_tokens_is_finite_not_a_loop() {
    let mut engine = test_engine(2);
    let mut source = test_definition("finite-token-source", "Artifact");
    source.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "sacrificePermanent",
            "permanent": { "kind": "chosenTarget", "id": "sacrificeToken" },
        }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "sacrificeToken",
                "minimum": { "kind": "integer", "value": 1 },
                "maximum": { "kind": "integer", "value": 1 },
                "candidates": {
                    "kind": "permanents",
                    "controller": {
                        "kind": "controllerOf",
                        "object": { "kind": "self" },
                    },
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "abilitySource" },
            },
            "amount": { "kind": "integer", "value": 0 },
        }],
    })];
    let mut battlefield = vec![test_instance("finite-token-source", source, "player-0")];
    battlefield.extend((0..6).map(|index| {
        let mut token = test_definition(&format!("finite-token-{index}"), "Token Creature");
        token.is_token = true;
        test_instance(&format!("finite-token-{index}"), token, "player-0")
    }));
    engine.state.players[0].battlefield = battlefield;
    let mut provider = CountedLoopDecisionProvider::default();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .run_priority_window(&mut provider)
        .expect("all six tokens can be consumed before priority is passed");

    assert_eq!(provider.number_requests, 0);
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "activatedAbilityPutOnStack")
            .count(),
        6
    );
    assert!(!engine.state.events.iter().any(|event| {
        matches!(
            event.kind.as_str(),
            "loopIterationCountChosen" | "decisionLoopAvoided" | "priorityLoopTerminated"
        )
    }));
}

#[test]
fn token_replacement_returns_to_an_equivalent_unbounded_state() {
    let mut engine = test_engine(2);
    let mut source = test_definition("token-replacement-source", "Artifact");
    source.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "sacrificePermanent",
            "permanent": { "kind": "chosenTarget", "id": "sacrificeToken" },
        }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "sacrificeToken",
                "minimum": { "kind": "integer", "value": 1 },
                "maximum": { "kind": "integer", "value": 1 },
                "candidates": {
                    "kind": "permanents",
                    "controller": {
                        "kind": "controllerOf",
                        "object": { "kind": "self" },
                    },
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "createTokens",
            "controller": {
                "kind": "controllerOf",
                "object": { "kind": "abilitySource" },
            },
            "quantity": { "kind": "integer", "value": 1 },
            "token": {
                "name": "Loop Fuel",
                "types": ["Creature"],
                "subtypes": ["Fuel"],
                "power": 0,
                "toughness": 1,
            },
        }],
    })];
    let mut fuel_definition = test_definition("token:loop fuel", "Creature - Fuel");
    fuel_definition.name = "Loop Fuel".to_string();
    fuel_definition.is_token = true;
    fuel_definition.is_game_piece = true;
    fuel_definition.power = Some("0".to_string());
    fuel_definition.toughness = Some("1".to_string());
    let mut fuel = test_instance("initial-loop-fuel", fuel_definition, "player-0");
    fuel.summoning_sick = true;
    engine.state.players[0].battlefield = vec![
        test_instance("token-replacement-source", source, "player-0"),
        fuel,
    ];
    let mut provider = CountedLoopDecisionProvider::default();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .run_priority_window(&mut provider)
        .expect("the state-equivalent token replacement is offered as a shortcut");

    assert_eq!(provider.number_requests, 1);
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.id == "token:loop fuel")
            .count(),
        1
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "loopIterationCountChosen"
            && event.detail["loopKind"] == "optionalStateLoop"
            && event.detail["stateNonDepleting"] == true
    }));
}

#[test]
fn direct_game_loss_completes_a_two_player_game() {
    let mut engine = test_engine(2);

    engine.eliminate_players(GameEndReason::SpellOrAbility, vec!["player-0".to_string()]);

    assert_eq!(engine.state.status, GameStatus::Completed);
    assert_eq!(
        engine
            .state
            .outcome
            .as_ref()
            .and_then(|outcome| outcome.winner.as_deref()),
        Some("player-1")
    );
    assert_eq!(
        engine.state.outcome.as_ref().map(|outcome| &outcome.reason),
        Some(&GameEndReason::SpellOrAbility)
    );
}

#[test]
fn resolution_selections_prune_impossible_combination_suffixes() {
    let objects = (0..46)
        .map(|index| format!("object-{index}"))
        .collect::<Vec<_>>();

    let selections = GameEngine::resolution_selections(&objects, 45, 128);

    assert_eq!(selections.len(), 46);
    assert!(selections.iter().all(|selection| selection.len() == 45));
}

#[test]
fn direct_card_selection_accepts_a_legal_combination_outside_precomputed_options() {
    struct DirectSelectionProvider {
        selected: Vec<String>,
    }

    impl DecisionProvider for DirectSelectionProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new(
                "direct card selection should not choose a precomputed option",
            ))
        }

        fn choose_card_instance_ids(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            Ok(self.selected.clone())
        }
    }

    let mut engine = test_engine(2);
    let candidates = (0..20)
        .map(|index| format!("library-land-{index}"))
        .collect::<Vec<_>>();
    let values = GameEngine::resolution_selections(&candidates, 2, 128);
    let selected = vec!["library-land-18".to_string(), "library-land-19".to_string()];
    assert!(!values.contains(&selected));
    let source = StackObject {
        id: "stack:large-land-search".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "large-land-search",
            test_definition("large-land-search", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut decisions = BTreeMap::new();
    let mut provider = DirectSelectionProvider {
        selected: selected.clone(),
    };

    engine
        .make_resolution_decision(
            "landsToFind",
            "player-0",
            &source,
            DecisionChoice::CardSelection {
                decision_id: "landsToFind".to_string(),
                candidate_card_instance_ids: candidates,
                minimum: 2,
                maximum: 2,
                prompt: "Choose exactly two lands.".to_string(),
                set_constraints: Vec::new(),
            },
            values,
            &mut decisions,
            &mut provider,
        )
        .expect("a legal direct selection resolves without a precomputed option");

    assert_eq!(decisions["landsToFind"], json!(selected));
}

#[test]
fn draw_then_choose_from_hand_and_order_for_library_resolves_in_sequence() {
    struct HandThenOrderProvider {
        call_index: usize,
        selected: Vec<String>,
        ordered: Vec<String>,
    }

    impl DecisionProvider for HandThenOrderProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new(
                "draw-and-return decisions should use direct card choices",
            ))
        }

        fn choose_card_instance_ids(
            &mut self,
            state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            self.call_index += 1;
            match request.choice.as_ref() {
                Some(DecisionChoice::CardSelection {
                    candidate_card_instance_ids,
                    minimum,
                    maximum,
                    ..
                }) => {
                    assert_eq!(self.call_index, 1);
                    assert_eq!(state.players[0].hand.len(), 7);
                    assert_eq!((*minimum, *maximum), (2, 2));
                    let hand_ids = state.players[0]
                        .hand
                        .iter()
                        .map(|card| card.instance_id.clone())
                        .collect::<BTreeSet<_>>();
                    assert_eq!(
                        candidate_card_instance_ids
                            .iter()
                            .cloned()
                            .collect::<BTreeSet<_>>(),
                        hand_ids,
                    );
                    Ok(self.selected.clone())
                }
                Some(DecisionChoice::CardOrder {
                    card_instance_ids, ..
                }) => {
                    assert_eq!(self.call_index, 2);
                    assert_eq!(
                        card_instance_ids.iter().cloned().collect::<BTreeSet<_>>(),
                        self.selected.iter().cloned().collect::<BTreeSet<_>>(),
                    );
                    Ok(self.ordered.clone())
                }
                choice => Err(EngineError::new(format!(
                    "unexpected draw-and-return choice: {choice:?}",
                ))),
            }
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].hand = (0..4)
        .map(|index| {
            let id = format!("kept-{index}");
            test_instance(&id, test_definition(&id, "Instant"), "player-0")
        })
        .collect();
    engine.state.players[0].library = ["library-bottom", "draw-3", "draw-2", "draw-1"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Sorcery"), "player-0"))
        .collect();
    let source = StackObject {
        id: "stack:draw-and-return".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "draw-and-return-source",
            test_definition("draw-and-return-source", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut provider = HandThenOrderProvider {
        call_index: 0,
        selected: vec!["kept-1".to_string(), "draw-2".to_string()],
        ordered: vec!["draw-2".to_string(), "kept-1".to_string()],
    };
    let effects = json!([
        {
            "kind": "drawCards",
            "player": { "kind": "abilityController" },
            "count": { "kind": "integer", "value": 3 },
        },
        {
            "kind": "chooseCards",
            "id": "cardsForLibrary",
            "player": { "kind": "abilityController" },
            "minimum": { "kind": "integer", "value": 2 },
            "maximum": { "kind": "integer", "value": 2 },
            "candidates": {
                "kind": "cards",
                "zone": { "kind": "hand", "player": { "kind": "abilityController" } },
                "where": Value::Null,
            },
        },
        {
            "kind": "chooseOrder",
            "id": "cardsForLibraryOrder",
            "player": { "kind": "abilityController" },
            "objects": { "kind": "decisionResult", "decisionId": "cardsForLibrary" },
        },
        {
            "kind": "moveCards",
            "cards": {
                "kind": "decisionResult",
                "decisionId": "cardsForLibraryOrder",
            },
            "to": {
                "kind": "library",
                "player": { "kind": "abilityController" },
                "position": "top",
            },
        },
    ]);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &effects,
            &source,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("draw, hand selection, ordering, and library move resolve");

    assert_eq!(provider.call_index, 2);
    assert_eq!(engine.state.players[0].hand.len(), 5);
    assert_eq!(
        engine.state.players[0]
            .library
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        vec!["library-bottom", "kept-1", "draw-2"],
    );
}

#[test]
fn searched_card_is_put_on_top_after_the_library_is_shuffled() {
    struct SearchSelectionProvider;

    impl DecisionProvider for SearchSelectionProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new(
                "library search uses direct card selection",
            ))
        }

        fn choose_card_instance_ids(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            match request.choice.as_ref() {
                Some(DecisionChoice::CardSelection {
                    candidate_card_instance_ids,
                    minimum,
                    maximum,
                    ..
                }) => {
                    assert_eq!((*minimum, *maximum), (0, 1));
                    assert_eq!(candidate_card_instance_ids, &["basic-land".to_string()]);
                    Ok(vec!["basic-land".to_string()])
                }
                choice => Err(EngineError::new(format!(
                    "unexpected library-search choice: {choice:?}",
                ))),
            }
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].library = vec![
        test_instance(
            "other-card",
            test_definition("other-card", "Sorcery"),
            "player-0",
        ),
        test_instance(
            "basic-land",
            test_definition("basic-land", "Basic Land - Forest"),
            "player-0",
        ),
    ];
    let source = StackObject {
        id: "stack:search-to-top".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "search-source",
            test_definition("search-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([
        {
            "kind": "chooseCards",
            "id": "searchedCards",
            "player": { "kind": "abilityController" },
            "minimum": 0,
            "maximum": 1,
            "candidates": {
                "kind": "cards",
                "zone": { "kind": "library", "player": { "kind": "abilityController" } },
                "where": {
                    "kind": "and",
                    "operands": [
                        { "kind": "typeLineContains", "value": "Basic" },
                        { "kind": "cardTypeContains", "value": "Land" },
                    ],
                },
            },
        },
        {
            "kind": "revealCards",
            "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
        },
        {
            "kind": "shuffleZone",
            "zone": { "kind": "library", "player": { "kind": "abilityController" } },
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
            "to": {
                "kind": "library",
                "player": { "kind": "abilityController" },
                "position": "top",
            },
        },
    ]);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &effects,
            &source,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut SearchSelectionProvider,
        )
        .expect("search, reveal, shuffle, and top placement resolve");

    assert_eq!(
        engine.state.players[0]
            .library
            .last()
            .map(|card| card.instance_id.as_str()),
        Some("basic-land")
    );
}

#[test]
fn split_library_search_moves_one_selected_card_to_each_destination() {
    struct SplitSearchSelectionProvider {
        call_index: usize,
    }

    impl DecisionProvider for SplitSearchSelectionProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new("split library search uses card selection"))
        }

        fn choose_card_instance_ids(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            let Some(DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                minimum,
                maximum,
                ..
            }) = request.choice.as_ref()
            else {
                return Err(EngineError::new("expected split-search card selection"));
            };
            let selection = match self.call_index {
                0 => {
                    assert_eq!((*minimum, *maximum), (0, 2));
                    assert_eq!(
                        candidate_card_instance_ids,
                        &["basic-1".to_string(), "basic-2".to_string()]
                    );
                    vec!["basic-1".to_string(), "basic-2".to_string()]
                }
                1 => {
                    assert_eq!((*minimum, *maximum), (1, 1));
                    assert_eq!(
                        candidate_card_instance_ids,
                        &["basic-1".to_string(), "basic-2".to_string()]
                    );
                    vec!["basic-1".to_string()]
                }
                _ => return Err(EngineError::new("unexpected split-search decision")),
            };
            self.call_index += 1;
            Ok(selection)
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].library = vec![
        test_instance(
            "basic-1",
            test_definition("basic-1", "Basic Land - Forest"),
            "player-0",
        ),
        test_instance(
            "other-card",
            test_definition("other-card", "Sorcery"),
            "player-0",
        ),
        test_instance(
            "basic-2",
            test_definition("basic-2", "Basic Land - Island"),
            "player-0",
        ),
    ];
    let source = StackObject {
        id: "stack:split-search".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "search-source",
            test_definition("search-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([
        {
            "kind": "chooseCards",
            "id": "searchedCards",
            "player": { "kind": "abilityController" },
            "minimum": 0,
            "maximum": 2,
            "candidates": {
                "kind": "cards",
                "zone": { "kind": "library", "player": { "kind": "abilityController" } },
                "where": {
                    "kind": "and",
                    "operands": [
                        { "kind": "typeLineContains", "value": "Basic" },
                        { "kind": "cardTypeContains", "value": "Land" },
                    ],
                },
            },
        },
        {
            "kind": "revealCards",
            "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
        },
        {
            "kind": "chooseCards",
            "id": "battlefieldCard",
            "player": { "kind": "abilityController" },
            "from": { "kind": "decisionResult", "decisionId": "searchedCards" },
            "count": { "kind": "integer", "value": 1 },
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "battlefieldCard" },
            "to": {
                "kind": "battlefield",
                "player": { "kind": "abilityController" },
                "tapped": true,
            },
        },
        {
            "kind": "moveCards",
            "cards": {
                "kind": "setDifference",
                "left": { "kind": "decisionResult", "decisionId": "searchedCards" },
                "right": { "kind": "decisionResult", "decisionId": "battlefieldCard" },
            },
            "to": { "kind": "hand", "player": { "kind": "abilityController" } },
        },
        {
            "kind": "shuffleZone",
            "zone": { "kind": "library", "player": { "kind": "abilityController" } },
        },
    ]);
    let mut provider = SplitSearchSelectionProvider { call_index: 0 };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &effects,
            &source,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("split library search resolves");

    assert_eq!(provider.call_index, 2);
    assert_eq!(
        engine.state.players[0].battlefield[0].instance_id,
        "basic-1"
    );
    assert!(engine.state.players[0].battlefield[0].tapped);
    assert_eq!(
        engine.state.players[0]
            .hand
            .last()
            .expect("the second selected basic is put into hand")
            .instance_id,
        "basic-2"
    );
    assert_eq!(engine.state.players[0].library[0].instance_id, "other-card");
}

#[test]
fn ordinal_triggered_effect_applies_one_branch_per_resolution() {
    let mut engine = test_engine(2);
    engine.state.players[0].library = vec![test_instance(
        "draw-card",
        test_definition("draw-card", "Sorcery"),
        "player-0",
    )];
    engine.state.players[0].battlefield = vec![
        test_instance(
            "creature-1",
            test_definition("creature-1", "Creature - Citizen"),
            "player-0",
        ),
        test_instance(
            "creature-2",
            test_definition("creature-2", "Creature - Soldier"),
            "player-0",
        ),
    ];
    let source = StackObject {
        id: "stack:ordinal".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "ordinal-source",
            test_definition("ordinal-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([{
        "kind": "resolveOrdinalTriggeredAbility",
        "id": "ordinal-test",
        "branches": [
            {
                "ordinal": 1,
                "effects": [{
                    "kind": "gainLife",
                    "player": { "kind": "abilityController" },
                    "amount": { "kind": "integer", "value": 1 },
                }],
            },
            {
                "ordinal": 2,
                "effects": [{
                    "kind": "drawCards",
                    "player": { "kind": "abilityController" },
                    "count": { "kind": "integer", "value": 1 },
                }],
            },
            {
                "ordinal": 3,
                "effects": [{
                    "kind": "putCounters",
                    "permanent": {
                        "kind": "eachPermanent",
                        "player": { "kind": "abilityController" },
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    },
                    "counter": "+1/+1",
                    "count": { "kind": "integer", "value": 1 },
                }],
            },
        ],
    }]);
    let mut provider = EmeritusDecisionProvider;
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for _ in 0..3 {
        engine
            .execute_effects(
                &effects,
                &source,
                &mut bindings,
                &mut decisions,
                &mut provider,
            )
            .expect("ordinal branch resolves");
    }

    assert_eq!(engine.state.players[0].life, 21);
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "draw-card")
    );
    for creature in &engine.state.players[0].battlefield {
        assert_eq!(creature.counters.get("+1/+1"), Some(&1));
    }
}

#[test]
fn promised_gift_effect_uses_the_bound_recipient_and_restricts_each_player() {
    let mut engine = test_engine(2);
    let source = StackObject {
        id: "stack:gift".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "gift-source",
            test_definition("gift-source", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let gift = json!([{
        "kind": "createTokens",
        "controller": { "kind": "boundValue", "id": "giftRecipient" },
        "quantity": { "kind": "integer", "value": 1 },
        "token": { "kind": "namedToken", "name": "Treasure" },
    }]);
    let restriction = json!([{
        "kind": "conditionalEffect",
        "condition": {
            "kind": "selectionNotEmpty",
            "selection": { "kind": "decisionResult", "decisionId": "giftRecipient" },
        },
        "then": [{
            "kind": "restrictPlayerActions",
            "player": { "kind": "eachPlayer" },
            "castSpells": true,
            "activateAbilities": false,
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }],
        "else": [],
    }]);
    let mut provider = EmeritusDecisionProvider;
    let mut bindings = BTreeMap::from([(
        "giftRecipient".to_string(),
        RuntimeBinding::Player("player-1".to_string()),
    )]);
    let mut decisions = BTreeMap::from([(
        "giftRecipient".to_string(),
        Value::String("player-1".to_string()),
    )]);

    engine
        .execute_effects(&gift, &source, &mut bindings, &mut decisions, &mut provider)
        .expect("gift effect resolves for the bound opponent");
    engine
        .execute_effects(
            &restriction,
            &source,
            &mut bindings,
            &mut decisions,
            &mut provider,
        )
        .expect("promised-gift followup resolves");

    assert_eq!(engine.state.players[0].battlefield.len(), 0);
    assert_eq!(engine.state.players[1].battlefield.len(), 1);
    assert_eq!(
        engine.state.players[1].battlefield[0].definition.name,
        "Treasure"
    );
    let restricted_players = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("playerActionRestriction"))
        .map(|modifier| modifier["playerId"].as_str().unwrap_or_default())
        .collect::<BTreeSet<_>>();
    assert_eq!(restricted_players, BTreeSet::from(["player-0", "player-1"]));
}

fn mana_source(
    instance_id: &str,
    type_line: &str,
    symbols: &str,
    spend_restriction: Option<Value>,
) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    let mut effect = json!({
        "kind": "addMana",
        "player": {
            "kind": "controllerOf",
            "object": { "kind": "self" },
        },
        "mana": symbols,
    });
    if let Some(restriction) = spend_restriction {
        effect["spendRestriction"] = restriction;
    }
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "tap",
            "object": { "kind": "self" },
        }],
        "effects": [effect],
    })];
    test_instance(instance_id, definition, "player-0")
}

fn commander_color_mana_source(instance_id: &str, type_line: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "tap",
            "object": { "kind": "self" },
        }],
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" },
            },
            "mana": {
                "kind": "chooseCommanderColor",
                "amount": { "kind": "integer", "value": 1 },
            },
        }],
    })];
    test_instance(instance_id, definition, "player-0")
}

fn test_commander_engine() -> GameEngine {
    let filler = test_definition("filler", "Basic Land - Plains");
    let mut commander = test_definition("test-commander", "Legendary Creature - Human");
    commander.name = "Test Commander".to_string();
    commander.is_commander = true;
    commander.mana_cost = "{0}".to_string();
    GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: vec![
                PlayerDeck {
                    cards: [vec![commander], vec![filler.clone(); 12]].concat(),
                    id: "player-0".to_string(),
                    name: "Player 0".to_string(),
                    starting_life: 40,
                },
                PlayerDeck {
                    cards: vec![filler; 12],
                    id: "player-1".to_string(),
                    name: "Player 1".to_string(),
                    starting_life: 40,
                },
            ],
            starting_player: 0,
        },
        91,
    )
    .expect("commander setup is valid")
}

#[test]
fn enter_trigger_scry_three_inspects_the_top_three_cards() {
    let mut engine = test_engine(2);
    let mut signal_definition = test_definition("threefold-signal", "Artifact");
    signal_definition.rules = no_lands_rules(
        "Threefold Signal",
        "Artifact",
        Some("{3}"),
        "When this artifact enters, scry 3.",
    );
    let signal = test_instance("threefold-signal", signal_definition, "player-0");
    engine.state.players[0].battlefield = vec![signal.clone()];
    engine.state.players[0].library = [
        "remaining-bottom",
        "remaining-top",
        "scry-third",
        "scry-second",
        "scry-first",
    ]
    .into_iter()
    .map(|id| test_instance(id, test_definition(id, "Sorcery"), "player-0"))
    .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let signal = engine.state.players[0].battlefield[0].clone();

    engine.enqueue_enter_battlefield_triggers(&signal);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the scry trigger resolves");

    let library = engine.state.players[0]
        .library
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(library.len(), 5);
    assert_eq!(&library[3..], &["remaining-bottom", "remaining-top"]);
    assert_eq!(
        library[..3].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from(["scry-first", "scry-second", "scry-third"])
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "abilityPerformed"
            && event.player_id.as_deref() == Some("player-0")
            && event.card_instance_id.as_deref() == Some("threefold-signal")
            && event.detail["abilityId"] == "scry"
    }));
}

#[test]
fn scry_two_uses_one_grouped_selection_then_orders_the_kept_cards() {
    #[derive(Default)]
    struct GroupedScryProvider {
        order_choices: usize,
        selection_choices: usize,
    }

    impl DecisionProvider for GroupedScryProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new("scry must use direct card choices"))
        }

        fn choose_card_instance_ids(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            match request.choice.as_ref() {
                Some(DecisionChoice::CardSelection {
                    candidate_card_instance_ids,
                    minimum,
                    maximum,
                    ..
                }) => {
                    self.selection_choices += 1;
                    assert_eq!(candidate_card_instance_ids, &["scry-top", "scry-second"]);
                    assert_eq!((*minimum, *maximum), (0, 2));
                    // Scry is the shared library partition: the grouped
                    // selection is the set sent to the bottom (CR 701.22a).
                    Ok(vec!["scry-top".to_string()])
                }
                Some(DecisionChoice::CardOrder {
                    card_instance_ids, ..
                }) => {
                    self.order_choices += 1;
                    Ok(card_instance_ids.clone())
                }
                choice => Err(EngineError::new(format!(
                    "unexpected grouped scry choice: {choice:?}"
                ))),
            }
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].library = ["library-bottom", "scry-second", "scry-top"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Sorcery"), "player-0"))
        .collect();
    let source = StackObject {
        id: "stack:scry-two".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "scry-source",
            test_definition("scry-source", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let scry_rule = no_lands_rules("Scry Source", "Instant", Some("{1}{U}"), "Scry 2.")
        .into_iter()
        .next()
        .expect("Scry 2 compiles to one spell ability");
    let mut provider = GroupedScryProvider::default();
    execute_effects_at_resolution_start(
        &mut engine,
        &scry_rule["effects"],
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut provider,
    )
    .expect("scry two resolves as one grouped choice");

    assert_eq!(provider.selection_choices, 1);
    assert!(provider.order_choices <= 2);
    let library = engine.state.players[0]
        .library
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    // Library order is bottom-first: the selected card is now under the
    // untouched card and the kept card remains on top.
    assert_eq!(library, ["scry-top", "library-bottom", "scry-second"]);
}

#[test]
fn looked_at_library_top_is_remembered_until_that_library_changes() {
    let mut engine = test_engine(2);
    engine.state.players[1].library = ["library-bottom", "known-top"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Instant"), "player-1"))
        .collect();
    let source = StackObject {
        id: "stack:bauble".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "mishras-bauble",
            test_definition("mishras-bauble", "Artifact"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    engine
        .execute_effect(
            &json!({
                "kind": "lookAtTopCards",
                "zone": {
                    "kind": "library",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                },
                "count": { "kind": "integer", "value": 1 },
                "bind": "lookedTopCards",
            }),
            None,
            &source,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("Bauble remembers the inspected top card");

    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("knownLibraryCards")
            && modifier["playerId"] == "player-1"
            && modifier["viewerId"] == "player-0"
            && modifier["cardInstanceIds"] == json!(["known-top"])
    }));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .draw_cards("player-1", 1)
        .expect("the opponent draws the known top card");
    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| value_kind(modifier) != Some("knownLibraryCards"))
    );
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("knownHandCards")
            && modifier["playerId"] == "player-1"
            && modifier["viewerId"] == "player-0"
            && modifier["cardInstanceIds"] == json!(["known-top"])
    }));
}

#[test]
fn starfield_shepherd_moves_the_selected_library_card_to_hand() {
    let mut engine = test_engine(2);
    let mut shepherd_definition = test_definition("starfield-shepherd", "Creature - Angel");
    shepherd_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [
            {
                "kind": "chooseCards",
                "id": "cardsToFind",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "library",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                    "where": {
                        "kind": "or",
                        "operands": [
                            {
                                "kind": "and",
                                "operands": [
                                    { "kind": "cardTypeContains", "value": "Basic" },
                                    { "kind": "subtypeContains", "value": "Plains" },
                                ],
                            },
                            {
                                "kind": "and",
                                "operands": [
                                    { "kind": "cardTypeContains", "value": "Creature" },
                                    {
                                        "kind": "compare",
                                        "operator": "<=",
                                        "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                                        "right": { "kind": "integer", "value": 1 },
                                    },
                                ],
                            },
                        ],
                    },
                },
                "minimum": 0,
                "maximum": 1,
            },
            {
                "kind": "revealCards",
                "cards": { "kind": "decisionResult", "decisionId": "cardsToFind" },
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "decisionResult", "decisionId": "cardsToFind" },
                "to": {
                    "kind": "hand",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
            {
                "kind": "shuffleZone",
                "zone": {
                    "kind": "library",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
        ],
    })];
    let shepherd = test_instance("starfield-shepherd", shepherd_definition, "player-0");
    let mut valid_creature = test_definition("one-drop", "Creature - Elf");
    valid_creature.mana_cost = "{W}".to_string();
    let mut invalid_creature = test_definition("three-drop", "Creature - Elf");
    invalid_creature.mana_cost = "{2}{W}".to_string();
    engine.state.players[0].battlefield = vec![shepherd.clone()];
    engine.state.players[0].library = vec![
        test_instance("three-drop", invalid_creature, "player-0"),
        test_instance("one-drop", valid_creature, "player-0"),
    ];

    engine.enqueue_enter_battlefield_triggers(&shepherd);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Starfield Shepherd's search resolves");

    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "one-drop")
    );
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .all(|card| card.instance_id != "one-drop")
    );
}

#[test]
fn opponent_library_cards_move_across_players_and_keep_linked_permissions() {
    let target_opponent = json!({ "kind": "chosenTarget", "id": "targetOpponent" });
    let controller = json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    let target_declaration = json!({
        "kind": "castingDeclaration",
        "decisions": [{
            "id": "targetOpponent",
            "kind": "target",
            "minimum": 1,
            "maximum": 1,
            "candidates": {
                "kind": "players",
                "where": { "kind": "isOpponentOf", "player": controller.clone() },
            },
        }],
    });

    let mut acquire_engine = test_engine(2);
    let mut acquire_definition = test_definition("generic-acquire", "Creature - Wizard");
    acquire_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "declaration": target_declaration.clone(),
        "effects": [
            {
                "kind": "chooseCards",
                "id": "searchedOpponentCard",
                "player": controller.clone(),
                "minimum": 0,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": { "kind": "library", "player": target_opponent.clone() },
                    "where": { "kind": "cardTypeContains", "value": "Artifact" },
                },
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "decisionResult", "decisionId": "searchedOpponentCard" },
                "to": { "kind": "battlefield", "player": controller.clone(), "tapped": false },
            },
        ],
    })];
    let acquire = test_instance("generic-acquire", acquire_definition, "player-0");
    let stolen_artifact = test_instance(
        "stolen-artifact",
        test_definition("stolen-artifact", "Artifact"),
        "player-1",
    );
    acquire_engine.state.players[0].battlefield = vec![acquire.clone()];
    acquire_engine.state.players[1].library = vec![stolen_artifact];
    acquire_engine.state.stack.push(StackObject {
        id: "stack:generic-acquire".to_string(),
        controller: "player-0".to_string(),
        card: acquire.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: acquire.definition.rules.first().cloned(),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetOpponent".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    });
    acquire_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    acquire_engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the cross-player battlefield search resolves");
    let acquired = acquire_engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "stolen-artifact")
        .expect("the selected opponent card moved to the controller's battlefield");
    assert_eq!(acquired.owner, "player-1");
    assert_eq!(acquired.controller, "player-0");
    assert!(acquire_engine.state.players[1].library.is_empty());

    let mut grasp_engine = test_engine(2);
    let mut grasp_definition = test_definition("generic-grasp", "Creature - Wizard");
    grasp_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "declaration": target_declaration,
        "effects": [
            {
                "kind": "chooseCards",
                "id": "searchedOpponentCard",
                "player": controller.clone(),
                "minimum": 0,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": { "kind": "library", "player": target_opponent },
                    "where": null,
                },
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "decisionResult", "decisionId": "searchedOpponentCard" },
                "to": { "kind": "exile", "player": { "kind": "chosenTarget", "id": "targetOpponent" }, "faceDown": true },
            },
            {
                "kind": "grantCardPermission",
                "player": controller,
                "cards": { "kind": "decisionResult", "decisionId": "searchedOpponentCard" },
                "permissions": ["lookAt", "play"],
                "play": {
                    "normalTimingApplies": true,
                    "normalCostsApply": true,
                    "castingModifier": { "kind": "none" },
                },
                "duration": { "kind": "whileObjectsRemainInZone", "zone": { "kind": "exile" } },
            },
        ],
    })];
    let grasp = test_instance("generic-grasp", grasp_definition, "player-0");
    grasp_engine.state.players[0].battlefield = vec![grasp.clone()];
    grasp_engine.state.players[1].library = vec![test_instance(
        "grasped-card",
        test_definition("grasped-card", "Sorcery"),
        "player-1",
    )];
    grasp_engine.state.stack.push(StackObject {
        id: "stack:generic-grasp".to_string(),
        controller: "player-0".to_string(),
        card: grasp.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: grasp.definition.rules.first().cloned(),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetOpponent".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    });
    grasp_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    grasp_engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the linked face-down exile search resolves");
    assert_eq!(grasp_engine.state.players[1].exile.len(), 1);
    assert_eq!(
        grasp_engine.state.players[1].exile[0].flags.get("faceDown"),
        Some(&true)
    );
    assert!(grasp_engine.state.permissions.iter().any(|permission| {
        permission["cardInstanceId"] == "grasped-card"
            && permission["playerId"] == "player-0"
            && permission["normalCostsApply"] == true
            && permission["spendManaAsAnyType"] == false
    }));
}

#[test]
fn card_choice_uses_the_player_named_by_the_candidate_zone() {
    struct TargetHandProvider {
        choice_was_presented: bool,
    }

    impl DecisionProvider for TargetHandProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            _request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            Err(EngineError::new(
                "target-hand selection should use the direct card choice",
            ))
        }

        fn choose_card_instance_ids(
            &mut self,
            state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<Vec<String>, EngineError> {
            self.choice_was_presented = true;
            assert!(state.rule_modifiers.iter().any(|modifier| {
                modifier["kind"] == "knownHandCards"
                    && modifier["playerId"] == "player-1"
                    && modifier["cardInstanceIds"] == json!(["target-land", "target-nonland"])
            }));
            let Some(DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                minimum,
                maximum,
                ..
            }) = request.choice.as_ref()
            else {
                return Err(EngineError::new("expected a target-hand card choice"));
            };
            assert_eq!((*minimum, *maximum), (1, 1));
            assert_eq!(
                candidate_card_instance_ids,
                &vec!["target-nonland".to_string()]
            );
            Ok(vec!["target-nonland".to_string()])
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![test_instance(
        "chooser-nonland",
        test_definition("chooser-nonland", "Instant"),
        "player-0",
    )];
    engine.state.players[1].hand = vec![
        test_instance(
            "target-land",
            test_definition("target-land", "Land"),
            "player-1",
        ),
        test_instance(
            "target-nonland",
            test_definition("target-nonland", "Sorcery"),
            "player-1",
        ),
    ];
    engine.state.stack.push(StackObject {
        id: "stack:target-hand-choice".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "target-hand-source",
            test_definition("target-hand-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [
                {
                    "kind": "revealHand",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                    "duration": { "kind": "untilEndOfCurrentTurn" },
                },
                {
                    "kind": "chooseCards",
                    "id": "discardedCard",
                    "player": { "kind": "abilityController" },
                    "minimum": { "kind": "integer", "value": 1 },
                    "maximum": { "kind": "integer", "value": 1 },
                    "candidates": {
                        "kind": "cards",
                        "zone": {
                            "kind": "hand",
                            "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                        },
                        "where": {
                            "kind": "not",
                            "operand": { "kind": "cardTypeContains", "value": "Land" },
                        },
                    },
                },
                {
                    "kind": "discardCards",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                    "cards": { "kind": "decisionResult", "decisionId": "discardedCard" },
                },
            ],
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    });

    let mut provider = TargetHandProvider {
        choice_was_presented: false,
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut provider)
        .expect("the targeted hand choice resolves");

    assert!(
        provider.choice_was_presented,
        "choosing from another player's hand must remain explicit even for one legal card"
    );

    assert_eq!(
        engine.state.players[0].hand[0].instance_id,
        "chooser-nonland"
    );
    assert_eq!(engine.state.players[1].hand[0].instance_id, "target-land");
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "target-nonland")
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "cardDiscarded"
            && event.player_id.as_deref() == Some("player-1")
            && event.card_instance_id.as_deref() == Some("target-nonland")
    }));
}

#[test]
fn protection_quality_prevents_matching_targets_damage_and_blockers() {
    let mut engine = test_engine(2);
    let mut protected_definition = test_definition("protected-angel", "Creature - Angel");
    protected_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [
            { "kind": "grantKeyword", "objects": { "kind": "self" }, "keyword": "flying" },
            { "kind": "grantProtection", "objects": { "kind": "self" }, "from": ["black"] },
        ],
    })];
    let protected = test_instance("protected-angel", protected_definition, "player-0");
    engine.state.players[0].battlefield = vec![protected.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let targeted_rule = json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetCreature",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "destroyPermanent",
            "permanent": { "kind": "chosenTarget", "id": "targetCreature" },
        }],
    });
    let mut black_spell = test_definition("black-spell", "Instant");
    black_spell.mana_cost = "{B}".to_string();
    black_spell.rules = vec![targeted_rule.clone()];
    assert!(
        engine
            .declarations_for_card(&black_spell, "player-1")
            .expect("black spell declarations evaluate")
            .is_empty()
    );
    let mut red_spell = test_definition("red-spell", "Instant");
    red_spell.mana_cost = "{R}".to_string();
    red_spell.rules = vec![targeted_rule];
    assert_eq!(
        engine
            .declarations_for_card(&red_spell, "player-1")
            .expect("red spell declarations evaluate")
            .len(),
        1
    );

    let mut black_creature_definition = test_definition("black-source", "Creature - Zombie");
    black_creature_definition.mana_cost = "{B}".to_string();
    black_creature_definition.rules = vec![json!({ "kind": "flying" })];
    let black_source = test_instance("black-source", black_creature_definition, "player-1");
    let mut red_creature_definition = test_definition("red-source", "Creature - Goblin");
    red_creature_definition.mana_cost = "{R}".to_string();
    red_creature_definition.rules = vec![json!({ "kind": "flying" })];
    let red_source = test_instance("red-source", red_creature_definition, "player-1");
    engine.state.players[1].battlefield = vec![black_source.clone(), red_source.clone()];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(!engine.can_block(&black_source, &protected));
    assert!(engine.can_block(&red_source, &protected));
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: protected.instance_id.clone(),
            },
            3,
            &black_source.instance_id,
        )
        .expect("protected damage resolves as prevention");
    assert_eq!(engine.state.players[0].battlefield[0].damage_marked, 0);
}

#[test]
fn generic_control_blink_and_each_player_sacrifice_mutate_the_right_zones() {
    let mut control_engine = test_engine(2);
    let target = test_instance(
        "stolen-permanent",
        test_definition("stolen-permanent", "Artifact"),
        "player-0",
    );
    let source = test_instance(
        "control-source",
        test_definition("control-source", "Creature"),
        "player-1",
    );
    control_engine.state.players[0].battlefield = vec![target.clone()];
    control_engine.state.players[1].battlefield = vec![source.clone()];
    control_engine.state.stack.push(StackObject {
        id: "gain-control".to_string(),
        controller: "player-1".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
            "effects": [{
                "kind": "gainControlPermanent",
                "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            }],
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: target.instance_id.clone(),
            },
        )]),
    });
    designate_fixture_stack_targets(&mut control_engine);
    control_engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("indefinite control resolves");
    assert!(control_engine.state.players[0].battlefield.is_empty());
    assert!(
        control_engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == target.instance_id
                && card.controller == "player-1"
                && card.owner == "player-0")
    );
    assert_eq!(
        control_engine.numeric_expression(
            &json!({
                "kind": "countPermanents",
                "where": Value::Null,
                "ownership": "notOwned",
            }),
            "player-1",
        ),
        Some(1)
    );

    let blink_target = test_instance(
        "blink-target",
        test_definition("blink-target", "Creature"),
        "player-0",
    );
    control_engine.state.players[0].battlefield = vec![blink_target.clone()];
    control_engine.state.stack.push(StackObject {
        id: "blink-control".to_string(),
        controller: "player-1".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
            "effects": [{
                "kind": "blinkPermanent",
                "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            }],
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: blink_target.instance_id.clone(),
            },
        )]),
    });
    designate_fixture_stack_targets(&mut control_engine);
    control_engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("blink under the ability controller resolves");
    assert!(
        control_engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == blink_target.instance_id
                && card.controller == "player-1"
                && card.owner == "player-0")
    );

    let mut sacrifice_engine = test_engine(2);
    let sacrifice_source = test_instance(
        "sacrifice-source",
        test_definition("sacrifice-source", "Creature"),
        "player-0",
    );
    sacrifice_engine.state.players[0].battlefield = vec![sacrifice_source.clone()];
    sacrifice_engine.state.players[1].battlefield = vec![test_instance(
        "opponent-creature",
        test_definition("opponent-creature", "Creature"),
        "player-1",
    )];
    sacrifice_engine.state.stack.push(StackObject {
        id: "each-sacrifice".to_string(),
        controller: "player-0".to_string(),
        card: sacrifice_source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
            "effects": [{
                "kind": "sacrificePermanentsEachPlayer",
                "scope": "allPlayers",
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "count": { "kind": "integer", "value": 1 },
            }],
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    sacrifice_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    sacrifice_engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("each player sacrifice resolves");
    assert!(
        sacrifice_engine
            .state
            .players
            .iter()
            .all(|player| player.battlefield.is_empty() && player.graveyard.len() == 1)
    );
}

#[test]
fn repeated_mass_blink_reuses_the_selected_permanents_each_iteration() {
    let mut engine = test_engine(2);
    let first = test_instance(
        "mass-blink-first",
        test_definition("mass-blink-first", "Creature"),
        "player-0",
    );
    let second = test_instance(
        "mass-blink-second",
        test_definition("mass-blink-second", "Artifact Creature"),
        "player-0",
    );
    engine.state.players[0]
        .battlefield
        .extend([first.clone(), second.clone()]);
    let stack_object = StackObject {
        id: "stack:mass-blink".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "mass-blink-source",
            test_definition("mass-blink-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut decisions = BTreeMap::from([(
        "blinkPermanents".to_string(),
        json!([first.instance_id, second.instance_id]),
    )]);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &json!({
                "kind": "blinkPermanents",
                "objects": {
                    "kind": "decisionResult",
                    "decisionId": "blinkPermanents",
                },
                "repeat": { "kind": "integer", "value": 2 },
            }),
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("each selected permanent blinks twice");

    assert_eq!(engine.state.players[0].battlefield.len(), 2);
    assert!(engine.state.players[0].exile.is_empty());
    assert_eq!(
        engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "permanentBlinked")
            .count(),
        4
    );
}

#[test]
fn commander_starts_in_command_zone_and_accumulates_cast_tax() {
    let mut engine = test_commander_engine();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].land_plays_remaining = 1;

    assert_eq!(engine.state.players[0].command_zone.len(), 1);
    assert_eq!(engine.state.commanders[0].casts_from_command_zone, 0);
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .chain(&engine.state.players[0].hand)
            .all(|card| card.definition.name != "Test Commander")
    );

    let first_cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions["castSourceZone"] == "commandZone"
        })
        .expect("the commander can be cast from the command zone without tax");
    engine
        .apply_priority_action(&first_cast, &mut EmeritusDecisionProvider)
        .expect("the first commander cast succeeds");
    assert_eq!(engine.state.commanders[0].casts_from_command_zone, 1);

    let commander = engine
        .state
        .stack
        .pop()
        .expect("commander is on the stack")
        .card;
    engine.state.players[0].command_zone.push(commander);
    engine.commander_last_zones.insert(
        engine.state.commanders[0].card_instance_id.clone(),
        "commandZone".to_string(),
    );
    engine.state.players[0].battlefield = vec![
        test_instance(
            "tax-plains-1",
            test_definition("tax-plains-1", "Basic Land - Plains"),
            "player-0",
        ),
        test_instance(
            "tax-plains-2",
            test_definition("tax-plains-2", "Basic Land - Plains"),
            "player-0",
        ),
    ];

    let taxed_cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions["castSourceZone"] == "commandZone"
        })
        .expect("two generic mana make the taxed commander cast legal");
    assert_eq!(taxed_cast.payment_sources.len(), 2);
    assert!(taxed_cast.label.contains("commander tax {2}"));
}

#[test]
fn black_phyrexian_mana_prefers_black_mana_and_falls_back_to_two_life() {
    let requirement =
        parse_mana_requirement("{W}{U}{B/P}{R}{G}").expect("the Phyrexian mana cost parses");

    assert_eq!(
        phyrexian_life_payment(
            &["W", "U", "R", "G"].map(|symbol| (symbol.to_string(), false)),
            &requirement,
            40,
        ),
        Some(2)
    );
    assert_eq!(
        phyrexian_life_payment(
            &["W", "U", "B", "R", "G"].map(|symbol| (symbol.to_string(), false)),
            &requirement,
            40,
        ),
        Some(0)
    );
}

#[test]
fn snow_cost_requires_mana_produced_by_a_snow_source() {
    let requirement =
        parse_mana_requirement("{1}{S}").expect("the snow mana cost parses generically");
    assert_eq!(requirement.snow, 1);
    assert_eq!(requirement.generic, 1);
    assert_eq!(
        phyrexian_life_payment(
            &[("G".to_string(), false), ("C".to_string(), false)],
            &requirement,
            20,
        ),
        None
    );
    assert_eq!(
        phyrexian_life_payment(
            &[("G".to_string(), false), ("C".to_string(), true)],
            &requirement,
            20,
        ),
        Some(0)
    );
}

#[test]
fn omnath_can_pay_black_phyrexian_mana_with_two_life_from_the_command_zone() {
    let mut engine = test_commander_engine();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    let commander = engine.state.players[0]
        .command_zone
        .first_mut()
        .expect("the commander starts in the command zone");
    commander.definition.name = "Omnath, Locus of All".to_string();
    commander.definition.mana_cost = "{W}{U}{B/P}{R}{G}".to_string();
    // Deck loading records the commander's color identity explicitly.
    commander.definition.rules.push(json!({
        "kind": "rulesMarker",
        "text": "Color identity",
        "colorIdentity": ["W", "U", "B", "R", "G"],
    }));
    assert_eq!(
        card_color_symbols(&commander.definition),
        BTreeSet::from([
            "W".to_string(),
            "U".to_string(),
            "B".to_string(),
            "R".to_string(),
            "G".to_string(),
        ])
    );
    engine.state.players[0].battlefield = vec![
        commander_color_mana_source("command-tower", "Land"),
        commander_color_mana_source("arcane-signet", "Artifact"),
        test_instance(
            "forest",
            test_definition("forest", "Basic Land - Forest"),
            "player-0",
        ),
        test_instance(
            "island",
            test_definition("island", "Basic Land - Island"),
            "player-0",
        ),
    ];

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref()
                    == engine.state.commanders[0].card_instance_id.as_str().into()
        })
        .expect("four colored sources and two life make Omnath castable");
    assert_eq!(cast.payment_sources.len(), 4);
    assert!(
        cast.decisions["manaPayment"]
            .as_array()
            .is_some_and(|payments| {
                payments.iter().any(|payment| {
                    value_kind(payment) == Some("phyrexianManaPayment") && payment["lifePaid"] == 2
                })
            }),
        "unexpected Omnath payment: {cast:?}"
    );

    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("Omnath is cast after paying two life for black Phyrexian mana");

    assert_eq!(engine.state.players[0].life, 38);
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].card.definition.name,
        "Omnath, Locus of All"
    );
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "lifePaid"
            && event.card_instance_id.as_deref()
                == Some(engine.state.commanders[0].card_instance_id.as_str())
            && event.detail["amount"] == 2
            && event.detail["reason"] == "phyrexianMana"
    }));
}

#[test]
fn commander_owner_can_move_it_back_to_command_zone() {
    let mut engine = test_commander_engine();
    let commander = engine.state.players[0]
        .command_zone
        .pop()
        .expect("commander starts in its command zone");
    let commander_id = commander.instance_id.clone();
    engine.state.players[0].graveyard.push(commander);

    engine
        .resolve_commander_zone_choices(&mut EmeritusDecisionProvider)
        .expect("commander zone choice resolves");

    assert!(
        engine.state.players[0]
            .command_zone
            .iter()
            .any(|card| card.instance_id == commander_id)
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .all(|card| card.instance_id != commander_id)
    );
}

#[test]
fn twenty_one_combat_damage_from_one_commander_eliminates_a_player() {
    let mut engine = test_commander_engine();
    let mut commander = engine.state.players[0]
        .command_zone
        .pop()
        .expect("commander starts in its command zone");
    commander.definition.power = Some("21".to_string());
    commander.definition.toughness = Some("21".to_string());
    let commander_id = commander.instance_id.clone();
    engine.state.players[0].battlefield.push(commander);
    let attacks = BTreeMap::from([(
        commander_id.clone(),
        AttackAssignment {
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        },
    )]);

    engine
        .resolve_combat_damage(&attacks, &BTreeMap::new(), &BTreeMap::new())
        .expect("commander combat damage resolves");

    assert_eq!(engine.state.players[1].life, 19);
    assert_eq!(engine.state.players[1].commander_damage[0].amount, 21);
    assert_eq!(
        engine.state.outcome.as_ref().map(|outcome| &outcome.reason),
        Some(&GameEndReason::CommanderDamage)
    );
}

#[test]
fn omnath_converts_unspent_mana_to_black_between_steps() {
    let mut engine = test_engine(2);
    let mut omnath = test_definition("omnath", "Legendary Creature - Elemental");
    omnath.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" }
        },
        "modifiers": [{
            "kind": "convertUnspentMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "to": "B"
        }]
    })];
    engine.state.players[0].battlefield = vec![test_instance("omnath", omnath, "player-0")];
    engine.state.players[0].mana_pool = vec![
        FloatingMana {
            symbol: "W".to_string(),
            spend_restriction: None,
        },
        FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        },
    ];

    engine.transition_to_step(GameStep::PrecombatMain);

    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["B", "B"]
    );
}

#[test]
fn transform_cards_switch_characteristics_and_active_rules() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("sephiroth", "Legendary Creature - Human Soldier");
    definition.name = "Sephiroth, Fabled SOLDIER".to_string();
    definition.power = Some("3".to_string());
    definition.toughness = Some("3".to_string());
    definition.rules = vec![
        json!({
            "kind": "triggeredAbility",
            "activeFaceIndex": 0,
            "source": { "kind": "self" },
            "event": {
                "kind": "permanentDied",
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        }),
        json!({
            "kind": "keywordAbility",
            "activeFaceIndex": 1,
            "source": { "kind": "self" },
            "ability": { "kind": "flying" },
        }),
        json!({
            "kind": "rulesMarker",
            "text": "Transformable card faces.",
            "transformFaces": [
                {
                    "name": "Sephiroth, Fabled SOLDIER",
                    "typeLine": "Legendary Creature - Human Soldier",
                    "manaCost": "{2}{B}",
                    "power": "3",
                    "toughness": "3",
                },
                {
                    "name": "Sephiroth, One-Winged Angel",
                    "typeLine": "Legendary Creature - Angel Nightmare",
                    "manaCost": "",
                    "power": "5",
                    "toughness": "5",
                },
            ],
        }),
    ];
    let source = test_instance("sephiroth", definition, "player-0");
    assert_eq!(source.definition.name, "Sephiroth, Fabled SOLDIER");
    assert_eq!(current_power(&source), 3);
    assert!(!has_keyword(&source.definition, "flying"));
    engine.state.players[0].battlefield.push(source);

    let transformed = engine
        .transform_permanent("sephiroth", Some(1))
        .expect("Sephiroth transforms");
    assert_eq!(transformed.definition.name, "Sephiroth, One-Winged Angel");
    assert_eq!(
        transformed.definition.type_line,
        "Legendary Creature - Angel Nightmare"
    );
    assert_eq!(current_power(&transformed), 5);
    assert!(has_keyword(&transformed.definition, "flying"));
    assert!(
        transformed
            .definition
            .rules
            .iter()
            .all(|rule| rule["activeFaceIndex"].as_u64() != Some(0))
    );

    let front = engine
        .transform_permanent("sephiroth", Some(0))
        .expect("Sephiroth transforms back");
    assert_eq!(front.definition.name, "Sephiroth, Fabled SOLDIER");
    assert_eq!(current_power(&front), 3);
    assert!(!has_keyword(&front.definition, "flying"));
}

fn ecc_test_stack(card_name: &str) -> StackObject {
    StackObject {
        id: format!("stack:{card_name}"),
        controller: "player-0".to_string(),
        card: test_instance(card_name, test_definition(card_name, "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

#[test]
fn tamiyo_returns_transformed_with_printed_starting_loyalty() {
    let definition = compile_playable_card(PlayableCardInput {
        id: "tamiyo".to_string(),
        face_id: Some("tamiyo-front".to_string()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("0".to_string()),
        toughness: Some("3".to_string()),
        oracle: OracleCardParseRequest {
            card_name: "Tamiyo, Inquisitive Student // Tamiyo, Seasoned Scholar".to_string(),
            type_line:
                "Legendary Creature - Moonfolk Wizard // Legendary Planeswalker - Tamiyo"
                    .to_string(),
            mana_cost: None,
            oracle_text: None,
            layout: Some("transform".to_string()),
            faces: vec![
                OracleCardFace {
                    id: "tamiyo-front".to_string(),
                    name: "Tamiyo, Inquisitive Student".to_string(),
                    type_line: "Legendary Creature - Moonfolk Wizard".to_string(),
                    mana_cost: Some("{U}".to_string()),
                    oracle_text: "When you draw your third card in a turn, exile Tamiyo, then return her to the battlefield transformed under her owner's control.".to_string(),
                    power: Some("0".to_string()),
                    toughness: Some("3".to_string()),
                    loyalty: None,
                },
                OracleCardFace {
                    id: "tamiyo-back".to_string(),
                    name: "Tamiyo, Seasoned Scholar".to_string(),
                    type_line: "Legendary Planeswalker - Tamiyo".to_string(),
                    mana_cost: Some(String::new()),
                    oracle_text: String::new(),
                    power: None,
                    toughness: None,
                    loyalty: Some("3".to_string()),
                },
            ],
        },
    })
    .expect("Tamiyo compiles")
    .card;
    let mut engine = test_engine(2);
    engine.state.players[0]
        .battlefield
        .push(test_instance("tamiyo", definition, "player-0"));
    engine.state.players[0].library = (0..3)
        .map(|index| {
            test_instance(
                &format!("draw-{index}"),
                test_definition(&format!("draw-{index}"), "Sorcery"),
                "player-0",
            )
        })
        .collect();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .draw_cards("player-0", 3)
        .expect("the third card is drawn");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].ability_kind.as_deref(),
        Some("triggeredAbility")
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Tamiyo's triggered ability resolves");

    let tamiyo = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "tamiyo")
        .expect("Tamiyo remains on the battlefield");
    assert_eq!(tamiyo.definition.name, "Tamiyo, Seasoned Scholar");
    assert_eq!(tamiyo.counters.get("loyalty"), Some(&3));
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .all(|card| card.instance_id != "tamiyo")
    );
}

#[test]
fn tamiyo_returns_transformed_after_her_controllers_third_draw() {
    let mut engine = test_engine(2);
    let definition = compile_playable_card(PlayableCardInput {
        id: "tamiyo".to_string(),
        face_id: Some("tamiyo-front".to_string()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("0".to_string()),
        toughness: Some("3".to_string()),
        oracle: OracleCardParseRequest {
            card_name: "Tamiyo, Inquisitive Student // Tamiyo, Seasoned Scholar".to_string(),
            type_line:
                "Legendary Creature - Moonfolk Wizard // Legendary Planeswalker - Tamiyo"
                    .to_string(),
            mana_cost: None,
            oracle_text: None,
            layout: Some("transform".to_string()),
            faces: vec![
                OracleCardFace {
                    id: "tamiyo-front".to_string(),
                    name: "Tamiyo, Inquisitive Student".to_string(),
                    type_line: "Legendary Creature - Moonfolk Wizard".to_string(),
                    mana_cost: Some("{U}".to_string()),
                    oracle_text: "Flying\nWhenever Tamiyo attacks, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")\nWhen you draw your third card in a turn, exile Tamiyo, then return her to the battlefield transformed under her owner's control.".to_string(),
                    power: Some("0".to_string()),
                    toughness: Some("3".to_string()),
                    loyalty: None,
                },
                OracleCardFace {
                    id: "tamiyo-back".to_string(),
                    name: "Tamiyo, Seasoned Scholar".to_string(),
                    type_line: "Legendary Planeswalker - Tamiyo".to_string(),
                    mana_cost: Some(String::new()),
                    oracle_text: "+2: Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets -1/-0 until end of turn.\n\u{2212}3: Return target instant or sorcery card from your graveyard to your hand. If it's a green card, add one mana of any color.\n\u{2212}7: Draw cards equal to half the number of cards in your library, rounded up. You get an emblem with \"You have no maximum hand size.\"".to_string(),
                    power: None,
                    toughness: None,
                    loyalty: Some("2".to_string()),
                },
            ],
        },
    })
    .expect("Tamiyo compiles")
    .card;
    engine.state.players[0].battlefield = vec![test_instance("tamiyo", definition, "player-0")];
    engine.state.players[0].library = (0..3)
        .map(|index| {
            test_instance(
                &format!("tamiyo-draw-{index}"),
                test_definition(&format!("tamiyo-draw-{index}"), "Instant"),
                "player-0",
            )
        })
        .collect();
    let mut provider = EmeritusDecisionProvider;

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for draw_number in 1..=3 {
        engine
            .draw_cards_with_replacements("player-0", 1, &mut provider)
            .expect("Tamiyo's controller draws a card");
        assert_eq!(engine.state.stack.len(), usize::from(draw_number == 3));
    }

    engine
        .resolve_top_stack(&mut provider)
        .expect("Tamiyo's third-card trigger resolves");

    let tamiyo = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "tamiyo")
        .expect("Tamiyo returns to the battlefield");
    assert_eq!(tamiyo.definition.name, "Tamiyo, Seasoned Scholar");
    assert_eq!(
        tamiyo.definition.type_line,
        "Legendary Planeswalker - Tamiyo"
    );
    assert_eq!(tamiyo.flags.get("transformed"), Some(&true));
    assert_eq!(tamiyo.counters.get("loyalty"), Some(&2));
    assert_eq!(tamiyo.controller, "player-0");
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .all(|card| card.instance_id != "tamiyo")
    );
}

#[test]
fn tamiyo_investigates_when_she_attacks_without_an_external_card_catalog() {
    let rules = no_lands_rules(
        "Tamiyo, Inquisitive Student",
        "Legendary Creature - Moonfolk Wizard",
        Some("{U}"),
        "Flying\nWhenever Tamiyo attacks, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")\nWhen you draw your third card in a turn, exile Tamiyo, then return her to the battlefield transformed under her owner's control.",
    );
    let mut definition = test_definition(
        "tamiyo-inquisitive-student",
        "Legendary Creature - Moonfolk Wizard",
    );
    definition.name = "Tamiyo, Inquisitive Student".to_string();
    definition.rules = rules;

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance("tamiyo", definition, "player-0")];
    engine.enqueue_declared_attacker_triggers(&["tamiyo".to_string()]);
    assert_eq!(engine.state.stack.len(), 1);

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Tamiyo's investigate trigger resolves");

    let clue = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.name == "Clue")
        .expect("investigate creates a Clue token");
    assert!(clue.definition.is_token);
    assert!(clue.definition.is_game_piece);
    assert!(clue.definition.type_line.contains("Artifact"));
    let draw_ability = clue
        .definition
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("activatedAbility"))
        .expect("the Clue has its activated draw ability");
    assert!(draw_ability["costs"].as_array().is_some_and(|costs| {
        costs.iter().any(|cost| {
            value_kind(cost) == Some("payMana") && cost["manaCost"].as_str() == Some("{2}")
        }) && costs
            .iter()
            .any(|cost| value_kind(cost) == Some("sacrificePermanent"))
    }));
    assert_eq!(draw_ability["effects"][0]["kind"], "drawCards");
    assert_eq!(draw_ability["effects"][0]["count"]["value"], 1);
}

fn engine_with_targeted_ward_permanent() -> GameEngine {
    let mut engine = test_engine(2);
    let mut ward_definition = test_definition("ward-permanent", "Creature - Avatar");
    ward_definition.name = "Emeritus".to_string();
    ward_definition.rules = vec![json!({
        "kind": "keywordAbilityGroup",
        "source": { "kind": "self" },
        "abilities": [
            { "kind": "flying" },
            {
                "kind": "ward",
                "cost": {
                    "kind": "payMana",
                    "manaCost": "{2}",
                },
            },
        ],
    })];
    let ward_permanent = test_instance("ward-permanent", ward_definition, "player-1");
    engine.state.players[1].battlefield = vec![ward_permanent];
    engine.state.players[0].battlefield = vec![
        mana_source("island-a", "Basic Land - Island", "{U}", None),
        mana_source("island-b", "Basic Land - Island", "{U}", None),
    ];

    let mut spell_definition = test_definition("targeting-spell", "Instant");
    spell_definition.name = "Targeting Spell".to_string();
    let spell = test_instance("targeting-spell", spell_definition, "player-0");
    let targets = BTreeMap::from([(
        "targetPermanent".to_string(),
        TargetRef::Permanent {
            instance_id: "ward-permanent".to_string(),
        },
    )]);
    engine.state.stack.push(StackObject {
        id: "stack:targeting-spell".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: targets.clone(),
    });
    engine
        .enqueue_targeting_triggers("stack:targeting-spell", &targets)
        .expect("supported targeting costs");
    engine
}

fn city_of_brass(instance_id: &str) -> CardInstance {
    let mut city = mana_source(instance_id, "Land", "{W}", None);
    city.definition.name = "City of Brass".to_string();
    city.definition.rules.push(json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentTapped",
            "object": { "kind": "self" }
        },
        "effects": [{
            "kind": "dealDamage",
            "source": { "kind": "self" },
            "amount": { "kind": "integer", "value": 1 },
            "recipient": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            }
        }]
    }));
    city
}

fn reflecting_pool(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Land");
    definition.name = "Reflecting Pool".to_string();
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "mana": {
                "kind": "manaTypesLandsYouControlCouldProduce",
                "amount": 1
            }
        }]
    })];
    test_instance(instance_id, definition, "player-0")
}

fn exotic_orchard(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Land");
    definition.name = "Exotic Orchard".to_string();
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "mana": {
                "kind": "manaColorsLandsOpponentsControlCouldProduce",
                "amount": 1
            }
        }]
    })];
    test_instance(instance_id, definition, "player-0")
}

fn talon_gates(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Land - Gate");
    definition.name = "Talon Gates of Madara".to_string();
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [
            { "kind": "payMana", "manaCost": "{1}" },
            { "kind": "tap", "object": { "kind": "self" } }
        ],
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "mana": { "kind": "chooseColor", "amount": 1 }
        }]
    })];
    test_instance(instance_id, definition, "player-0")
}

fn sacrifice_mana_source(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Artifact");
    definition.name = "Sacrifice Mana Source".to_string();
    definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "sacrificePermanent",
            "permanent": {
                "kind": "chosenTarget",
                "id": "sacrificeCost1"
            }
        }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "sacrificeCost1",
                "minimum": { "kind": "integer", "value": 1 },
                "maximum": { "kind": "integer", "value": 1 },
                "candidates": {
                    "kind": "permanents",
                    "controller": {
                        "kind": "controllerOf",
                        "object": { "kind": "self" }
                    },
                    "where": {
                        "kind": "cardTypeContains",
                        "value": "Creature"
                    }
                }
            }]
        },
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "mana": "{C}{C}"
        }]
    })];
    test_instance(instance_id, definition, "player-0")
}

fn engine_with_offspring_creature() -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("agate-instigator", "Creature - Lizard Rogue");
    definition.name = "Agate Instigator".to_string();
    definition.mana_cost = "{1}{R}".to_string();
    definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "offspring",
                "cost": { "kind": "payMana", "manaCost": "{1}{R}" },
                "repeatable": false,
                "trigger": {
                    "event": {
                        "kind": "enterBattlefield",
                        "object": { "kind": "self" },
                    },
                    "condition": {
                        "kind": "offspringCostWasPaid",
                        "spell": { "kind": "self" },
                    },
                    "effects": [{
                        "kind": "createTokens",
                        "controller": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" },
                        },
                        "quantity": { "kind": "integer", "value": 1 },
                        "token": {
                            "kind": "copyOf",
                            "object": { "kind": "self" },
                            "except": [{
                                "kind": "setBasePowerToughness",
                                "power": { "kind": "integer", "value": 1 },
                                "toughness": { "kind": "integer", "value": 1 },
                            }],
                        },
                    }],
                },
            },
        }),
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "haste" },
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("agate", definition, "player-0")];
    engine.state.players[0].battlefield = (0..4)
        .map(|index| {
            mana_source(
                &format!("mountain-{index}"),
                "Basic Land - Mountain",
                "{R}",
                None,
            )
        })
        .collect();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn smothering_abomination(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Creature - Eldrazi");
    definition.name = "Smothering Abomination".to_string();
    definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "devoid" }
        }),
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "flying" }
        }),
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "stepBegan",
                "step": "upkeep",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                }
            },
            "effects": [{
                "kind": "sacrificePermanents",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "count": { "kind": "integer", "value": 1 }
            }]
        }),
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "permanentDied",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "reason": "sacrificed"
            },
            "effects": [{
                "kind": "drawCards",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "count": { "kind": "integer", "value": 1 }
            }]
        }),
    ];
    test_instance(instance_id, definition, "player-0")
}

fn endrek_sahr(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Legendary Creature - Human Wizard");
    definition.name = "Endrek Sahr, Master Breeder".to_string();
    definition.mana_cost = "{4}{B}".to_string();
    definition.rules = vec![
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "spellCast",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "where": { "kind": "cardTypeContains", "value": "Creature" }
            },
            "effects": [{
                "kind": "createTokens",
                "controller": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "quantity": { "kind": "triggeringSpellManaValue" },
                "token": {
                    "types": ["Creature"],
                    "subtypes": ["Thrull"],
                    "power": 1,
                    "toughness": 1
                }
            }]
        }),
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "stateConditionMet",
                "condition": {
                    "kind": "compare",
                    "operator": ">=",
                    "left": {
                        "kind": "countPermanents",
                        "player": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" }
                        },
                        "where": { "kind": "subtypeContains", "value": "Thrull" }
                    },
                    "right": { "kind": "integer", "value": 7 }
                }
            },
            "effects": [{
                "kind": "sacrificePermanent",
                "permanent": { "kind": "self" }
            }]
        }),
    ];
    test_instance(instance_id, definition, "player-0")
}

fn thrull_token(instance_id: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, "Creature - Thrull");
    definition.name = "Thrull Token".to_string();
    definition.is_token = true;
    definition.power = Some("1".to_string());
    definition.toughness = Some("1".to_string());
    test_instance(instance_id, definition, "player-0")
}

fn floating_mana(symbols: &[&str]) -> Vec<FloatingMana> {
    symbols
        .iter()
        .map(|symbol| FloatingMana {
            symbol: (*symbol).to_string(),
            spend_restriction: None,
        })
        .collect()
}

#[test]
fn endrek_sahr_creature_spell_trigger_creates_tokens_from_mana_value() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![endrek_sahr("endrek")];
    let mut creature = test_definition("three-drop", "Creature - Beast");
    creature.mana_cost = "{2}{B}".to_string();
    engine.state.players[0].hand = vec![test_instance("three-drop", creature, "player-0")];
    engine.state.players[0].mana_pool = floating_mana(&["W", "W", "B"]);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("three-drop")
        })
        .expect("three-mana creature can be cast");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("creature spell is cast");

    assert_eq!(engine.state.stack.len(), 2);
    let trigger = engine.state.stack.last().expect("Endrek trigger is on top");
    assert_eq!(trigger.card.instance_id, "endrek");
    assert_eq!(trigger.decisions["triggeringSpellManaValue"], 3);

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Endrek cast trigger resolves");
    let thrull_count = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| type_line_contains(&card.definition.type_line, "Thrull"))
        .count();
    assert_eq!(thrull_count, 3);
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].card.instance_id, "three-drop");
}

#[test]
fn endrek_sahr_threshold_trigger_is_deduplicated_and_sacrifices_source() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![endrek_sahr("endrek")];
    engine.state.players[0]
        .battlefield
        .extend((0..6).map(|index| thrull_token(&format!("thrull-{index}"))));
    let mut creature = test_definition("one-drop", "Creature - Zombie");
    creature.mana_cost = "{B}".to_string();
    engine.state.players[0].hand = vec![test_instance("one-drop", creature, "player-0")];
    engine.state.players[0].mana_pool = floating_mana(&["B"]);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("one-drop")
        })
        .expect("one-mana creature can be cast");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("creature spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Endrek token trigger resolves");

    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| type_line_contains(&card.definition.type_line, "Thrull"))
            .count(),
        7
    );
    assert_eq!(engine.state.stack.len(), 2);
    assert_eq!(
        engine.state.stack.last().and_then(|object| {
            object
                .ability_rule
                .as_ref()
                .and_then(|rule| rule["event"]["kind"].as_str())
        }),
        Some("stateConditionMet")
    );

    engine.check_state_based_actions();
    engine.check_state_based_actions();
    assert_eq!(engine.state.stack.len(), 2);

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Endrek threshold trigger resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "endrek")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "endrek")
    );
    assert_eq!(engine.state.stack.len(), 1);
}

#[test]
fn smothering_abomination_upkeep_sacrifices_then_draws_from_its_trigger() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        smothering_abomination("abomination"),
        test_instance(
            "fodder",
            test_definition("fodder", "Creature - Eldrazi Spawn"),
            "player-0",
        ),
    ];
    let hand_size = engine.state.players[0].hand.len();
    let library_size = engine.state.players[0].library.len();

    engine.enqueue_step_triggers("upkeep");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0]
            .ability_rule
            .as_ref()
            .map(|rule| &rule["event"]["step"]),
        Some(&Value::String("upkeep".to_string()))
    );

    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut provider)
        .expect("upkeep sacrifice trigger resolves");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "fodder")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "abomination")
    );
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0]
            .ability_rule
            .as_ref()
            .map(|rule| &rule["event"]["reason"]),
        Some(&Value::String("sacrificed".to_string()))
    );

    engine
        .resolve_top_stack(&mut provider)
        .expect("sacrifice draw trigger resolves");
    assert_eq!(engine.state.players[0].hand.len(), hand_size + 1);
    assert_eq!(engine.state.players[0].library.len(), library_size - 1);
}

#[test]
fn smothering_abomination_self_sacrifice_still_draws_a_card() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![smothering_abomination("abomination")];
    let hand_size = engine.state.players[0].hand.len();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("abomination", "sacrificed")
        .expect("Smothering Abomination is sacrificed");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("last-known sacrifice trigger resolves");

    assert_eq!(engine.state.players[0].hand.len(), hand_size + 1);
}

#[test]
fn talon_gates_pays_one_then_adds_the_chosen_color_without_using_the_stack() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![talon_gates("talon")];

    assert!(
        engine
            .legal_priority_actions(0)
            .iter()
            .all(|action| action.card_instance_id.as_deref() != Some("talon")),
        "Talon cannot pay its own generic cost"
    );

    engine.state.players[0].battlefield.push(mana_source(
        "wastes",
        "Basic Land - Wastes",
        "{C}",
        None,
    ));
    let talon_actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.card_instance_id.as_deref() == Some("talon")
                && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
        })
        .collect::<Vec<_>>();
    assert_eq!(talon_actions.len(), 5);
    assert_eq!(
        talon_actions
            .iter()
            .map(|action| action.decisions["manaProduced"][0]
                .as_str()
                .expect("chosen mana symbol"))
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["W", "U", "B", "R", "G"])
    );
    let white_action = talon_actions
        .into_iter()
        .find(|action| action.decisions["manaProduced"] == json!(["W"]))
        .expect("white Talon action");
    assert_eq!(white_action.payment_sources, vec!["wastes".to_string()]);

    engine
        .apply_priority_action(&white_action, &mut EmeritusDecisionProvider)
        .expect("Talon mana ability resolves immediately");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == "talon")
            .is_some_and(|card| card.tapped)
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == "wastes")
            .is_some_and(|card| card.tapped)
    );
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["W"]
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn talon_gates_makes_a_white_spell_castable_through_its_activation_cost() {
    let mut engine = test_engine(2);
    let mut spell = test_definition("white-spell", "Sorcery");
    spell.mana_cost = "{W}".to_string();
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "amount": { "kind": "integer", "value": 1 }
        }]
    })];
    engine.state.players[0].hand = vec![test_instance("white-spell", spell, "player-0")];
    engine.state.players[0].battlefield = vec![
        talon_gates("talon"),
        mana_source("wastes", "Basic Land - Wastes", "{C}", None),
    ];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("white-spell")
        })
        .expect("Talon can turn the Wastes mana into white for the spell");
    assert_eq!(
        cast.payment_sources,
        vec!["wastes".to_string(), "talon".to_string()]
    );
    assert_eq!(cast.decisions["manaPayment"][0]["mana"], json!(["C"]));
    assert_eq!(cast.decisions["manaPayment"][1]["mana"], json!(["W"]));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("white spell is cast through Talon");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
    assert!(engine.state.players[0].mana_pool.is_empty());
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].card.instance_id, "white-spell");
}

#[test]
fn sacrifice_cost_mana_ability_resolves_immediately_without_tapping_source() {
    let mut engine = test_engine(2);
    let mut source = sacrifice_mana_source("altar");
    source.tapped = true;
    engine.state.players[0].battlefield = vec![
        source,
        test_instance(
            "fodder",
            test_definition("fodder", "Creature - Thrull"),
            "player-0",
        ),
    ];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("altar")
                && matches!(
                    action.targets.get("sacrificeCost1"),
                    Some(TargetRef::Permanent { instance_id }) if instance_id == "fodder"
                )
        })
        .expect("sacrifice mana ability can choose a creature");
    assert_eq!(action.decisions["tapSource"], false);

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("sacrifice mana ability resolves immediately");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "fodder")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "altar")
    );
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "C"]
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn basic_land_subtype_does_not_duplicate_its_parsed_mana_ability() {
    let engine = test_engine(2);
    let forest = mana_source("forest", "Basic Land - Forest", "{G}", None);

    let choices = engine.mana_choices_for_permanent(&forest, None, true, true);

    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].symbols, vec!["G".to_string()]);
    assert_eq!(choices[0].native_rule_index(), Some(0));
}

#[test]
fn reflecting_pool_derives_unique_types_without_recursive_bootstrap() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![reflecting_pool("pool-a"), reflecting_pool("pool-b")];
    let pool = engine.state.players[0].battlefield[0].clone();
    assert!(
        engine
            .mana_choices_for_permanent(&pool, None, true, true)
            .is_empty(),
        "Reflecting Pools alone cannot bootstrap a mana type"
    );

    engine.state.players[0].battlefield.extend([
        mana_source("island", "Basic Land - Island", "{U}", None),
        mana_source("wastes", "Basic Land - Wastes", "{C}", None),
    ]);
    let choices = engine
        .mana_choices_for_permanent(&pool, None, true, true)
        .into_iter()
        .map(|choice| choice.symbols)
        .collect::<Vec<_>>();

    assert_eq!(choices, vec![vec!["U".to_string()], vec!["C".to_string()]]);
    let second_pool = engine.state.players[0].battlefield[1].clone();
    assert_eq!(
        engine
            .mana_choices_for_permanent(&second_pool, None, true, true)
            .into_iter()
            .map(|choice| choice.symbols)
            .collect::<Vec<_>>(),
        choices
    );
}

#[test]
fn enchanted_land_mana_triggers_are_folded_into_the_mana_action() {
    let mut engine = test_engine(2);
    let land = mana_source("forest", "Land", "{G}", None);
    let mut aura_definition = test_definition("fertile-ground", "Enchantment - Aura");
    aura_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "attachedPermanentManaAbilityActivated",
            "object": { "kind": "self" },
        },
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "triggeringPermanent" },
            },
            "mana": { "kind": "chooseColor", "amount": { "kind": "integer", "value": 1 } },
        }],
    })];
    let mut aura = test_instance("fertile-ground", aura_definition, "player-0");
    aura.attached_to = Some("forest".to_string());
    engine.state.players[0].battlefield = vec![land, aura];

    let choices = engine
        .mana_choices_for_permanent(&engine.state.players[0].battlefield[0], None, true, true)
        .into_iter()
        .map(|choice| choice.symbols)
        .collect::<Vec<_>>();
    assert_eq!(choices.len(), 5);
    assert!(
        choices
            .iter()
            .all(|symbols| symbols.len() == 2 && symbols[0] == "G")
    );
    assert!(
        choices
            .iter()
            .any(|symbols| symbols == &vec!["G".to_string(), "W".to_string()])
    );

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("forest")
                && action.decisions["manaProduced"] == json!(["G", "U"])
        })
        .expect("the combined green-blue mana action is legal");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("the enchanted land mana action resolves");
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["G", "U"]
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn continuous_power_bonus_updates_topiary_lecturer_stats_and_mana() {
    let mut engine = test_engine(2);
    let mut lecturer_definition = test_definition("topiary-lecturer", "Creature - Elf Druid");
    lecturer_definition.power = Some("1".to_string());
    lecturer_definition.toughness = Some("2".to_string());
    lecturer_definition.rules = vec![json!({
        "kind": "manaAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "effects": [{
            "kind": "addMana",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "mana": {
                "kind": "fixedMana",
                "symbol": "G",
                "amount": { "kind": "powerOf", "object": { "kind": "self" } },
            },
        }],
    })];
    let lecturer = test_instance("topiary-lecturer", lecturer_definition, "player-0");

    let mut aura_definition = test_definition("plus-one-aura", "Enchantment - Aura");
    aura_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": { "kind": "attachedPermanent", "attachment": { "kind": "self" } },
            "power": { "kind": "integer", "value": 1 },
            "toughness": { "kind": "integer", "value": 1 },
        }],
    })];
    let mut aura = test_instance("plus-one-aura", aura_definition, "player-0");
    aura.attached_to = Some("topiary-lecturer".to_string());
    engine.state.players[0].battlefield = vec![lecturer, aura];

    let stats = GameEngine::effective_power_toughness(&engine.state);
    assert_eq!(stats["topiary-lecturer"].current_power, 2);
    assert_eq!(stats["topiary-lecturer"].current_toughness, 3);

    let lecturer = &engine.state.players[0].battlefield[0];
    let choices = engine.mana_choices_for_permanent(lecturer, None, true, true);
    assert!(choices.iter().any(|choice| choice.symbols == ["G", "G"]));
}

#[test]
fn exotic_orchard_requires_colors_from_opposing_lands_on_the_battlefield() {
    let mut engine = test_engine(3);
    engine.state.players[0].battlefield = vec![exotic_orchard("orchard")];

    // CR 106.7: with no opposing land defining a color, the ability can still
    // be activated, but it produces no mana. It is never a source of a color.
    let orchard_outputs = |engine: &GameEngine| {
        engine
            .legal_priority_actions(0)
            .into_iter()
            .filter(|action| action.card_instance_id.as_deref() == Some("orchard"))
            .map(|action| action.decisions["manaProduced"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        orchard_outputs(&engine),
        vec![json!([])],
        "Exotic Orchard produces no mana before an opposing land could produce a color"
    );

    let mut opposing_rock = mana_source("mana-rock", "Artifact", "{U}", None);
    opposing_rock.owner = "player-1".to_string();
    opposing_rock.controller = "player-1".to_string();
    engine.state.players[1].battlefield = vec![opposing_rock];
    assert_eq!(
        orchard_outputs(&engine),
        vec![json!([])],
        "a nonland mana source does not satisfy Exotic Orchard's Oracle text"
    );

    let mut island = mana_source("island", "Basic Land - Island", "{U}", None);
    island.owner = "player-1".to_string();
    island.controller = "player-1".to_string();
    engine.state.players[1].battlefield.push(island);
    let mut mountain = mana_source("mountain", "Basic Land - Mountain", "{R}", None);
    mountain.owner = "player-2".to_string();
    mountain.controller = "player-2".to_string();
    let mut wastes = mana_source("wastes", "Basic Land - Wastes", "{C}", None);
    wastes.owner = "player-2".to_string();
    wastes.controller = "player-2".to_string();
    engine.state.players[2].battlefield = vec![mountain, wastes];

    assert_eq!(orchard_outputs(&engine), vec![json!(["U"]), json!(["R"])]);
}

#[test]
fn reflecting_pool_activates_and_pays_from_a_tapped_lands_mana_type() {
    let mut engine = test_engine(2);
    let mut island = mana_source("island", "Basic Land - Island", "{U}", None);
    island.tapped = true;
    engine.state.players[0].battlefield = vec![reflecting_pool("pool"), island];
    let mana_action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("pool")
                && action.decisions["manaProduced"] == json!(["U"])
        })
        .expect("Reflecting Pool can produce blue from a tapped Island");

    engine
        .apply_priority_action(&mana_action, &mut RandomAi::seeded(1))
        .expect("Reflecting Pool mana ability resolves");
    assert_eq!(engine.state.players[0].mana_pool[0].symbol, "U");

    let mut payment_engine = test_engine(2);
    let mut swamp = mana_source("swamp", "Basic Land - Swamp", "{B}", None);
    swamp.tapped = true;
    payment_engine.state.players[0].battlefield = vec![reflecting_pool("payment-pool"), swamp];
    let mut spell = test_definition("black-spell", "Instant");
    spell.mana_cost = "{B}".to_string();
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "amount": { "kind": "integer", "value": 1 }
        }]
    })];
    payment_engine.state.players[0].hand = vec![test_instance("black-spell", spell, "player-0")];
    payment_engine.state.step = GameStep::PrecombatMain;
    payment_engine.state.active_player = 0;
    let cast = payment_engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("black-spell")
        })
        .expect("Reflecting Pool can pay for a black spell");
    assert_eq!(cast.payment_sources, vec!["payment-pool".to_string()]);

    payment_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    payment_engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(1))
        .expect("spell is cast with Reflecting Pool");
    assert!(payment_engine.state.players[0].battlefield[0].tapped);
    assert_eq!(payment_engine.state.stack.len(), 1);
    assert_eq!(
        payment_engine.state.stack[0].card.instance_id,
        "black-spell"
    );
}

#[test]
fn impossible_payment_with_many_flexible_sources_is_pruned() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = (0..18)
        .map(|index| city_of_brass(&format!("city-{index}")))
        .collect();
    let impossible_cost = std::iter::repeat_n("{W}", 19).collect::<String>();
    let started = Instant::now();

    let payment =
        engine.payment_for_mana_costs(0, &[impossible_cost], &CostReservations::new(), None);

    assert!(payment.is_none());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "an impossible flexible payment should be rejected without combinatorial search"
    );
}

#[test]
fn city_of_brass_mana_activation_puts_its_damage_trigger_on_the_stack() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![city_of_brass("city")];
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("city")
                && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
        })
        .expect("City of Brass mana ability is legal");

    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("City of Brass produces mana");

    assert!(engine.state.players[0].battlefield[0].tapped);
    assert_eq!(engine.state.players[0].mana_pool[0].symbol, "W");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].ability_kind.as_deref(),
        Some("triggeredAbility")
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("City of Brass damage trigger resolves");
    assert_eq!(engine.state.players[0].life, 19);
}

#[test]
fn city_of_brass_payment_trigger_is_above_the_spell() {
    let mut engine = test_engine(2);
    let mut spell = test_definition("white-spell", "Instant");
    spell.mana_cost = "{W}".to_string();
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "amount": { "kind": "integer", "value": 1 }
        }]
    })];
    engine.state.players[0].hand = vec![test_instance("white-spell", spell, "player-0")];
    engine.state.players[0].battlefield = vec![city_of_brass("city")];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("white-spell")
        })
        .expect("City of Brass can pay for the spell");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("spell is cast using City of Brass");

    assert_eq!(engine.state.stack.len(), 2);
    assert_eq!(engine.state.stack[0].card.instance_id, "white-spell");
    assert_eq!(
        engine.state.stack[1].ability_kind.as_deref(),
        Some("triggeredAbility")
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("City of Brass trigger resolves before the spell");
    assert_eq!(engine.state.players[0].life, 19);
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].card.instance_id, "white-spell");
}

#[test]
fn payment_spends_floating_mana_before_tapping_a_source() {
    let mut engine = test_engine(2);
    engine.state.players[0].mana_pool = vec![FloatingMana {
        spend_restriction: None,
        symbol: "R".to_string(),
    }];
    engine.state.players[0].battlefield = vec![mana_source(
        "mountain",
        "Basic Land - Mountain",
        "{R}",
        None,
    )];

    let payment = engine
        .payment_for_mana_costs(
            0,
            &["{R}".to_string()],
            &CostReservations::new(),
            Some(&test_definition("spell", "Instant")),
        )
        .expect("floating mana pays the spell");

    assert_eq!(payment.pool_indices, vec![0]);
    assert!(payment.activations.is_empty());
}

#[test]
fn payment_prefers_matching_restricted_sources() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        mana_source("mountain", "Basic Land - Mountain", "{R}", None),
        mana_source(
            "tablet",
            "Artifact",
            "{R}{R}",
            Some(json!({
                "kind": "castSpell",
                "where": {
                    "kind": "or",
                    "operands": [
                        { "kind": "cardTypeContains", "value": "Instant" },
                        { "kind": "cardTypeContains", "value": "Sorcery" },
                    ],
                },
            })),
        ),
    ];

    let payment = engine
        .payment_for_mana_costs(
            0,
            &["{1}".to_string()],
            &CostReservations::new(),
            Some(&test_definition("spell", "Instant")),
        )
        .expect("restricted artifact mana pays the instant");

    assert_eq!(payment.activations.len(), 1);
    assert_eq!(payment.activations[0].source_id, "tablet");
}

#[test]
fn ally_encampment_and_plains_cast_great_divide_guide() {
    let mut engine = test_engine(2);
    let ally_restriction = json!({
        "kind": "castSpell",
        "where": { "kind": "subtypeContains", "value": "Ally" },
    });
    let mut encampment = mana_source("ally-encampment", "Land", "{G}", Some(ally_restriction));
    encampment.definition.name = "Ally Encampment".to_string();
    let mut guide = test_definition("great-divide-guide", "Creature - Human Scout Ally");
    guide.name = "Great Divide Guide".to_string();
    guide.mana_cost = "{1}{G}".to_string();
    let mut non_ally = test_definition("green-bear", "Creature - Bear");
    non_ally.mana_cost = "{1}{G}".to_string();
    engine.state.players[0].hand = vec![
        test_instance("great-divide-guide", guide, "player-0"),
        test_instance("green-bear", non_ally, "player-0"),
    ];
    engine.state.players[0].battlefield = vec![
        mana_source("plains", "Basic Land - Plains", "{W}", None),
        encampment,
    ];
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;

    let actions = engine.legal_priority_actions(0);
    assert!(actions.iter().all(|action| {
        action.kind != ActionKind::CastSpell
            || action.card_instance_id.as_deref() != Some("green-bear")
    }));
    let cast = actions
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("great-divide-guide")
        })
        .expect("Plains and Ally Encampment cast the green Ally spell");

    assert_eq!(
        cast.payment_sources.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from(["ally-encampment".to_string(), "plains".to_string()])
    );
}

#[test]
fn great_divide_guide_grants_mana_ability_to_mature_allies_only() {
    let mut engine = test_engine(2);
    let mut guide_definition = test_definition("great-divide-guide", "Creature - Human Scout Ally");
    guide_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "grantManaAbility",
            "objects": {
                "kind": "permanents",
                "controller": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "where": {
                    "kind": "or",
                    "operands": [
                        { "kind": "cardTypeContains", "value": "Land" },
                        { "kind": "subtypeContains", "value": "Ally" },
                    ],
                },
            },
            "mana": {
                "kind": "chooseColor",
                "amount": { "kind": "integer", "value": 1 },
            },
        }],
    })];
    let mut guide = test_instance("great-divide-guide", guide_definition, "player-0");
    guide.tapped = true;
    let mature_ally = test_instance(
        "mature-ally",
        test_definition("mature-ally", "Creature - Human Ally"),
        "player-0",
    );
    let non_ally = test_instance(
        "non-ally",
        test_definition("non-ally", "Creature - Human Scout"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![guide, mature_ally, non_ally];

    let ally_choices = engine.mana_choices_for_permanent(
        &engine.state.players[0].battlefield[1],
        None,
        true,
        true,
    );
    assert_eq!(
        ally_choices
            .iter()
            .map(|choice| choice.symbols.clone())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            vec!["B".to_string()],
            vec!["G".to_string()],
            vec!["R".to_string()],
            vec!["U".to_string()],
            vec!["W".to_string()],
        ])
    );
    assert!(
        engine
            .mana_choices_for_permanent(&engine.state.players[0].battlefield[2], None, true, true,)
            .is_empty()
    );

    let payment = engine
        .payment_for_mana_costs(0, &["{G}".to_string()], &CostReservations::new(), None)
        .expect("a mature Ally pays green through Great Divide Guide");
    assert_eq!(payment.activations[0].source_id, "mature-ally");

    engine.state.players[0].battlefield[1].summoning_sick = true;
    assert!(
        engine
            .payment_for_mana_costs(0, &["{G}".to_string()], &CostReservations::new(), None)
            .is_none(),
        "an Ally with summoning sickness cannot pay a tap-symbol cost"
    );
}

#[test]
fn parsed_shared_mana_abilities_apply_their_selector_and_spending_restriction() {
    let parse_static_rule = |name: &str, oracle_text: &str| {
        parse_oracle_card(OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: "Legendary Creature".to_string(),
            mana_cost: None,
            oracle_text: Some(oracle_text.to_string()),
            layout: None,
            faces: Vec::new(),
        })
        .abilities[0]
            .rule
            .clone()
            .expect("shared mana ability parses")
    };

    let mut jaheira_definition = test_definition("jaheira", "Legendary Creature - Human Elf Druid");
    jaheira_definition.rules = vec![parse_static_rule(
        "Jaheira",
        "Tokens you control have \"{T}: Add {G}.\"",
    )];
    let jaheira = test_instance("jaheira", jaheira_definition, "player-0");
    let mut token = test_instance(
        "creature-token",
        test_definition("creature-token", "Token Creature - Plant"),
        "player-0",
    );
    token.definition.is_token = true;

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![jaheira, token];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    // Granted mana abilities are admitted by the checked discovery session;
    // the legacy printed-only resolver never sees them.
    let choices = |engine: &GameEngine, index: usize| {
        super::mana_discovery_session::ManaDiscoverySession::new(engine)
            .mana_choices_for_permanent(
                &engine.state.players[0].battlefield[index],
                None,
                true,
                true,
            )
            .expect("checked mana discovery")
    };
    let token_choices = choices(&engine, 1);
    assert_eq!(token_choices.len(), 1);
    assert_eq!(token_choices[0].symbols, vec!["G".to_string()]);
    assert!(
        choices(&engine, 0).is_empty(),
        "the token criteria must not grant the ability to Jaheira"
    );

    let mut inga_definition = test_definition("inga-esika", "Legendary Creature - Human God");
    inga_definition.rules = vec![parse_static_rule(
        "Inga and Esika",
        "Creatures you control have vigilance and \"{T}: Add one mana of any color. Spend this mana only to cast a creature spell.\"",
    )];
    let mut inga = test_instance("inga-esika", inga_definition, "player-0");
    inga.tapped = true;
    let bear = test_instance(
        "bear",
        test_definition("bear", "Creature - Bear"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![inga, bear];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let restricted_choices = choices(&engine, 1);
    assert_eq!(restricted_choices.len(), 5);
    assert!(
        restricted_choices
            .iter()
            .all(|choice| choice
                .spend_restriction
                .as_ref()
                .is_some_and(|restriction| {
                    restriction["kind"] == "castSpell"
                        && restriction["where"]["kind"] == "cardTypeContains"
                        && restriction["where"]["value"] == "Creature"
                }))
    );
}

#[test]
fn parsed_variable_tribal_bonus_executes_with_counter_value_and_keyword_quantity() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Convergence".to_string(),
        type_line: "Legendary Creature - Eldrazi".to_string(),
        mana_cost: Some("{W}{U}{B}{R}{G}".to_string()),
        oracle_text: Some(
            "{W}{U}{B}{R}{G}: Creatures you control get +X/+X until end of turn, where X is the number of experience counters you have. Scions and Spawns you control gain indestructible and annihilator 1 until end of turn."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .as_ref()
        .expect("variable tribal activation parses canonically");

    let source = test_instance(
        "test-convergence",
        test_definition("test-convergence", "Legendary Creature - Eldrazi"),
        "player-0",
    );
    let scion = test_instance(
        "test-scion",
        test_definition("test-scion", "Creature - Eldrazi Scion"),
        "player-0",
    );
    let bear = test_instance(
        "test-bear",
        test_definition("test-bear", "Creature - Bear"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:test-convergence".to_string(),
        controller: "player-0".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut engine = test_engine(2);
    engine.state.players[0]
        .counters
        .insert("experience".to_string(), 3);
    engine.state.players[0].battlefield = vec![source, scion, bear];

    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut RandomAi::seeded(1),
        )
        .expect("variable tribal activation resolves");

    let scion = &engine.state.players[0].battlefield[1];
    let bear = &engine.state.players[0].battlefield[2];
    assert_eq!(engine.current_power(scion), 5);
    assert_eq!(engine.current_toughness(scion), 5);
    assert_eq!(engine.current_power(bear), 5);
    assert_eq!(engine.current_toughness(bear), 5);
    assert!(engine.permanent_has_keyword(scion, "indestructible"));
    assert!(!engine.permanent_has_keyword(bear, "indestructible"));
    assert!(scion.definition.rules.iter().any(|rule| {
        rule["ability"]["kind"] == "annihilator"
            && rule["ability"]["quantity"]["value"] == 1
            && rule["temporaryUntilTurn"] == engine.state.turn_number
    }));
}

#[test]
fn payment_uses_animated_lands_only_after_other_sources() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        mana_source("dual", "Land", "{U}", None),
        mana_source("animated", "Land Creature - Elemental", "{G}", None),
        mana_source("wastes", "Basic Land - Wastes", "{C}", None),
        mana_source("island", "Basic Land - Island", "{U}", None),
    ];
    engine.state.players[0].battlefield[0]
        .definition
        .rules
        .push(json!({
            "kind": "manaAbility",
            "source": { "kind": "self" },
            "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
            "effects": [{
                "kind": "addMana",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "mana": "{R}",
            }],
        }));

    let payment = engine
        .payment_for_mana_costs(
            0,
            &["{3}".to_string()],
            &CostReservations::new(),
            Some(&test_definition("spell", "Sorcery")),
        )
        .expect("three nonanimated sources pay the spell");
    let source_ids = payment
        .activations
        .iter()
        .map(|activation| activation.source_id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(source_ids, vec!["wastes", "island", "dual"]);
    assert!(!source_ids.contains(&"animated"));
}

#[test]
fn firebending_lesson_is_offered_with_a_creature_target_and_kicker() {
    let mut engine = test_engine(2);
    let mut lesson = test_definition("firebending-lesson", "Instant - Lesson");
    lesson.name = "Firebending Lesson".to_string();
    lesson.mana_cost = "{R}".to_string();
    lesson.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "kicker",
                "cost": { "kind": "payMana", "manaCost": "{4}" },
                "repeatable": false,
            },
        }),
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": [{
                    "id": "targetCreature",
                    "kind": "chooseTargets",
                    "minimum": 1,
                    "maximum": 1,
                    "candidates": {
                        "kind": "permanents",
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    },
                }],
            },
            "effects": [{
                "kind": "dealDamage",
                "source": { "kind": "self" },
                "amount": {
                    "kind": "conditionalValue",
                    "condition": {
                        "kind": "wasKicked",
                        "spell": { "kind": "self" },
                    },
                    "ifTrue": { "kind": "integer", "value": 5 },
                    "ifFalse": { "kind": "integer", "value": 2 },
                },
                "recipient": {
                    "kind": "chosenTarget",
                    "id": "targetCreature",
                },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("lesson", lesson, "player-0")];
    engine.state.players[0].battlefield = (0..5)
        .map(|index| {
            mana_source(
                &format!("mountain-{index}"),
                "Basic Land - Mountain",
                "{R}",
                None,
            )
        })
        .collect();
    engine.state.players[1].battlefield = vec![test_instance(
        "target-creature",
        test_definition("target-creature", "Creature"),
        "player-1",
    )];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let actions = engine.legal_priority_actions(0);
    let normal = actions.iter().find(|action| {
        action.kind == ActionKind::CastSpell
            && action.decisions.get("kicked") == Some(&Value::Bool(false))
    });
    let kicked = actions.iter().find(|action| {
        action.kind == ActionKind::CastSpell
            && action.decisions.get("kicked") == Some(&Value::Bool(true))
    });

    assert!(normal.is_some());
    assert!(kicked.is_some());
    assert_eq!(
        normal.map(|action| action.label.as_str()),
        Some("Cast Firebending Lesson from hand")
    );
    assert_eq!(
        kicked.map(|action| action.label.as_str()),
        Some("Cast Firebending Lesson with kicker {4} from hand")
    );
    assert_eq!(
        kicked.and_then(|action| action.targets.get("targetCreature")),
        Some(&TargetRef::Permanent {
            instance_id: "target-creature".to_string(),
        }),
    );
}

#[test]
fn offspring_offers_one_optional_cost_and_creates_a_one_one_copy_on_entry() {
    let decision_id = offspring_decision_id(0);
    let mut unpaid_engine = engine_with_offspring_creature();
    let unpaid_actions = unpaid_engine.legal_priority_actions(0);
    let unpaid = unpaid_actions
        .iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get(&decision_id) == Some(&Value::Bool(false))
        })
        .cloned()
        .expect("unpaid offspring action");
    assert_eq!(unpaid.label, "Cast Agate Instigator from hand");
    assert_eq!(unpaid.payment_sources.len(), 2);
    unpaid_engine
        .apply_priority_action(&unpaid, &mut RandomAi::seeded(1))
        .expect("cast without offspring");
    unpaid_engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve creature without offspring");
    assert!(unpaid_engine.state.stack.is_empty());
    assert_eq!(
        unpaid_engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.name == "Agate Instigator")
            .count(),
        1
    );

    let mut paid_engine = engine_with_offspring_creature();
    let paid_actions = paid_engine.legal_priority_actions(0);
    let paid_options = paid_actions
        .iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get(&decision_id) == Some(&Value::Bool(true))
        })
        .collect::<Vec<_>>();
    assert_eq!(paid_options.len(), 1);
    let paid = paid_options[0].clone();
    assert_eq!(
        paid.label,
        "Cast Agate Instigator with offspring {1}{R} from hand"
    );
    assert_eq!(paid.payment_sources.len(), 4);
    paid_engine
        .apply_priority_action(&paid, &mut RandomAi::seeded(1))
        .expect("cast with offspring");
    paid_engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve paid offspring creature");
    assert_eq!(paid_engine.state.stack.len(), 1);
    assert_eq!(
        paid_engine.state.stack[0]
            .ability_rule
            .as_ref()
            .map(|rule| &rule["effects"][0]["kind"]),
        Some(&Value::String("createTokens".to_string()))
    );
    paid_engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve offspring trigger");

    let copies = paid_engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.name == "Agate Instigator")
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 2);
    let token = copies
        .iter()
        .find(|card| card.definition.is_token)
        .expect("offspring token copy");
    assert_eq!(token.definition.power.as_deref(), Some("1"));
    assert_eq!(token.definition.toughness.as_deref(), Some("1"));
    assert_eq!(token.definition.mana_cost, "{1}{R}");
    assert_eq!(token.definition.rules.len(), 2);
    assert!(token.flags.get(&decision_id).is_none());
    assert!(paid_engine.state.stack.is_empty());
}

#[test]
fn countered_offspring_spell_never_creates_a_copy() {
    let decision_id = offspring_decision_id(0);
    let mut engine = engine_with_offspring_creature();
    let paid = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get(&decision_id) == Some(&Value::Bool(true))
        })
        .expect("paid offspring action");
    engine
        .apply_priority_action(&paid, &mut RandomAi::seeded(1))
        .expect("cast with offspring");
    let stack_id = engine.state.stack[0].id.clone();
    engine
        .counter_stack_object(&stack_id, "counterspell", "player-1", false)
        .expect("counter offspring spell");

    assert!(engine.state.stack.is_empty());
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|card| { card.definition.name != "Agate Instigator" })
    );
    assert_eq!(
        engine.state.players[0]
            .graveyard
            .iter()
            .filter(|card| card.definition.name == "Agate Instigator")
            .count(),
        1
    );
}

#[test]
fn ward_is_paid_on_resolution_or_counters_the_targeting_stack_object() {
    let mut declined_engine = engine_with_targeted_ward_permanent();
    assert_eq!(declined_engine.state.stack.len(), 2);
    assert_eq!(
        declined_engine.state.stack[1].ability_kind.as_deref(),
        Some("triggeredAbility")
    );
    declined_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    declined_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: false })
        .expect("decline ward payment");
    assert!(declined_engine.state.stack.is_empty());
    assert!(
        declined_engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "targeting-spell")
    );

    let mut paid_engine = engine_with_targeted_ward_permanent();
    paid_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: true })
        .expect("pay ward cost");
    assert_eq!(paid_engine.state.stack.len(), 1);
    assert_eq!(paid_engine.state.stack[0].id, "stack:targeting-spell");
    assert!(
        paid_engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
    assert!(paid_engine.state.events.iter().any(|event| {
        event.kind == "abilityPerformed"
            && event.detail["abilityId"] == "wardPaid"
            && event.detail["payload"]["stackId"] == "stack:targeting-spell"
            && event.player_id.as_deref() == Some("player-0")
            && event.card_instance_id.as_deref() == Some("ward-permanent")
            && event.detail["payload"]["cost"] == json!({"kind":"payMana","manaCost":"{2}"})
    }));
}

#[test]
fn ward_can_be_paid_with_generic_sacrifice_or_discard_costs() {
    let mut sacrifice_engine = engine_with_targeted_ward_permanent();
    sacrifice_engine.state.players[0]
        .battlefield
        .push(test_instance(
            "ward-payment-creature",
            test_definition("ward-payment-creature", "Creature - Citizen"),
            "player-0",
        ));
    sacrifice_engine.state.stack[1]
        .ability_rule
        .as_mut()
        .expect("ward trigger has a rule")["effects"][0]["then"][0]["cost"] = json!({
        "kind": "sacrificePermanent",
        "where": { "kind": "cardTypeContains", "value": "Creature" },
    });
    sacrifice_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    sacrifice_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: true })
        .expect("pay ward by sacrificing a creature");
    assert_eq!(sacrifice_engine.state.stack.len(), 1);
    assert!(
        sacrifice_engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| { card.instance_id == "ward-payment-creature" })
    );

    let mut discard_engine = engine_with_targeted_ward_permanent();
    discard_engine.state.players[0].hand = vec![
        test_instance(
            "ineligible-ward-card",
            test_definition("ineligible-ward-card", "Creature - Citizen"),
            "player-0",
        ),
        test_instance(
            "ward-payment-card",
            test_definition("ward-payment-card", "Sorcery"),
            "player-0",
        ),
    ];
    discard_engine.state.stack[1]
        .ability_rule
        .as_mut()
        .expect("ward trigger has a rule")["effects"][0]["then"][0]["cost"] = json!({
        "kind": "discardCard",
        "where": {
            "kind": "or",
            "operands": [
                { "kind": "cardTypeContains", "value": "Enchantment" },
                { "kind": "cardTypeContains", "value": "Instant" },
                { "kind": "cardTypeContains", "value": "Sorcery" },
            ],
        },
    });
    discard_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    discard_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: true })
        .expect("pay ward by discarding a card");
    assert_eq!(discard_engine.state.stack.len(), 1);
    assert_eq!(discard_engine.state.players[0].hand.len(), 1);
    assert_eq!(
        discard_engine.state.players[0].hand[0].instance_id,
        "ineligible-ward-card"
    );
    assert!(
        discard_engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| { card.instance_id == "ward-payment-card" })
    );

    let mut blight_engine = engine_with_targeted_ward_permanent();
    let mut ward_blight_definition = test_definition("ward-blight-creature", "Creature - Citizen");
    ward_blight_definition.power = Some("4".to_string());
    ward_blight_definition.toughness = Some("4".to_string());
    blight_engine.state.players[0]
        .battlefield
        .push(test_instance(
            "ward-blight-creature",
            ward_blight_definition,
            "player-0",
        ));
    blight_engine.state.players[1]
        .battlefield
        .push(test_instance(
            "opponent-creature",
            test_definition("opponent-creature", "Creature - Citizen"),
            "player-1",
        ));
    blight_engine.state.stack[1]
        .ability_rule
        .as_mut()
        .expect("ward trigger has a rule")["effects"][0]["then"][0]["cost"] = json!({
        "kind": "putCounters",
        "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
        "where": { "kind": "cardTypeContains", "value": "Creature" },
        "counter": "-1/-1",
        "count": { "kind": "integer", "value": 2 },
    });
    blight_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: true })
        .expect("pay ward with a blight cost");
    assert_eq!(blight_engine.state.stack.len(), 1);
    assert_eq!(
        blight_engine.state.players[0]
            .battlefield
            .iter()
            .find(|permanent| permanent.instance_id == "ward-blight-creature")
            .expect("the controlled creature remains on the battlefield")
            .counters["-1/-1"],
        2
    );
    assert!(
        blight_engine.state.players[1]
            .battlefield
            .iter()
            .find(|permanent| permanent.instance_id == "opponent-creature")
            .expect("the opposing creature remains on the battlefield")
            .counters
            .get("-1/-1")
            .is_none()
    );
}

#[test]
fn counter_unless_paid_uses_the_target_controller_and_exiles_when_declined() {
    let counter_rule = json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetSpell",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": { "kind": "spells" },
            }],
        },
        "effects":crate::engine::resolution_costs::optional_cost_program(
            "payment0",json!({"kind":"controllerOf","object":{"kind":"chosenTarget","id":"targetSpell"}}),
            json!({"kind":"payMana","manaCost":"{3}"}),vec![],
            vec![json!({"kind":"counterStackObject","object":{"kind":"chosenTarget","id":"targetSpell"},"exileInstead":true})],
        ),
    });
    let build_engine = || {
        let mut engine = test_engine(2);
        let mut target_definition = test_definition("target-spell", "Sorcery");
        target_definition.name = "Target Spell".to_string();
        let target_spell = test_instance("target-spell", target_definition, "player-1");
        engine.state.stack.push(StackObject {
            id: "stack:target".to_string(),
            controller: "player-1".to_string(),
            card: target_spell,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        });
        let mut counter_definition = test_definition("no-more-lies", "Instant");
        counter_definition.name = "No More Lies".to_string();
        counter_definition.rules = vec![counter_rule.clone()];
        let counter_spell = test_instance("no-more-lies", counter_definition, "player-0");
        engine.state.stack.push(StackObject {
            id: "stack:counter".to_string(),
            controller: "player-0".to_string(),
            card: counter_spell,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::from([(
                "targetSpell".to_string(),
                TargetRef::StackObject {
                    stack_id: "stack:target".to_string(),
                },
            )]),
        });
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        engine
    };

    let mut declined_engine = build_engine();
    declined_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: false })
        .expect("decline counter payment");
    assert!(declined_engine.state.stack.is_empty());
    assert!(
        declined_engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == "target-spell")
    );

    let mut paid_engine = build_engine();
    paid_engine.state.players[1].battlefield = (0..3)
        .map(|index| {
            let mut source = mana_source(
                &format!("opponent-island-{index}"),
                "Basic Land - Island",
                "{U}",
                None,
            );
            source.owner = "player-1".to_string();
            source.controller = "player-1".to_string();
            source
        })
        .collect();
    paid_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    paid_engine
        .resolve_top_stack(&mut WardDecisionProvider { pay: true })
        .expect("pay counter cost");
    assert_eq!(paid_engine.state.stack.len(), 1);
    assert_eq!(paid_engine.state.stack[0].id, "stack:target");
    assert!(
        paid_engine.state.players[1]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
}

#[test]
fn cycling_pays_and_discards_from_hand_before_drawing_on_resolution() {
    let mut engine = test_engine(2);
    let mut cycling_definition = test_definition("cycling-card", "Instant");
    cycling_definition.name = "Sheltered Cycle".to_string();
    cycling_definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "cycling",
                "cost": {
                    "kind": "payMana",
                    "manaCost": "{2}",
                },
                "activationZone": "hand",
                "costs": [{
                    "kind": "discardCard",
                    "card": { "kind": "self" },
                }],
                "effects": [{
                    "kind": "drawCards",
                    "player": {
                        "kind": "controllerOf",
                        "object": { "kind": "self" },
                    },
                    "count": { "kind": "integer", "value": 1 },
                }],
            },
        }),
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": { "kind": "sourceCycled", "object": { "kind": "self" } },
            "effects": [{
                "kind": "destroyPermanent",
                "permanent": {
                    "kind": "eachPermanent",
                    "where": { "kind": "cardTypeContains", "value": "Artifact" },
                },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance(
        "cycling-card",
        cycling_definition,
        "player-0",
    )];
    engine.state.players[0].library = vec![test_instance(
        "drawn-card",
        test_definition("drawn-card", "Creature - Test"),
        "player-0",
    )];
    engine.state.players[0].battlefield = vec![
        mana_source("island-a", "Basic Land - Island", "{U}", None),
        mana_source("island-b", "Basic Land - Island", "{U}", None),
        test_instance(
            "friendly-artifact",
            test_definition("friendly-artifact", "Artifact"),
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield.push(test_instance(
        "opposing-artifact",
        test_definition("opposing-artifact", "Artifact"),
        "player-1",
    ));

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.decisions.get("cycling") == Some(&Value::Bool(true))
        })
        .expect("cycling action");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("activate cycling");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "cycling-card")
    );
    assert_eq!(engine.state.stack.len(), 2);
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|permanent| has_card_type(&permanent.definition, "Land"))
            .all(|permanent| permanent.tapped)
    );

    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve cycling trigger");
    assert!(engine.state.players.iter().all(|player| {
        player
            .battlefield
            .iter()
            .all(|permanent| !has_card_type(&permanent.definition, "Artifact"))
    }));

    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve cycling");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "drawn-card")
    );
}

#[test]
fn graveyard_cast_reanimation_can_copy_and_retarget_the_resolving_spell() {
    let mut engine = test_engine(2);
    let target_filter = json!({
        "kind": "and",
        "operands": [
            {
                "kind": "compare",
                "operator": "<=",
                "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                "right": { "kind": "integer", "value": 3 },
            }
        ],
    });
    let rule = json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetGraveyardCard",
                "kind": "chooseTargets",
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "graveyard",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                    "where": target_filter,
                },
                "minimum": 1,
                "maximum": 1,
            }],
        },
        "effects": [
            {
                "kind": "moveTargetCard",
                "card": { "kind": "chosenTarget", "id": "targetGraveyardCard" },
                "to": "battlefield",
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                "tapped": false,
            },
            {
                "kind": "copyResolvingSpellIfCastFromZone",
                "zone": "graveyard",
                "optional": true,
                "chooseNewTargets": true,
            },
        ],
    });
    let mut spell_definition = test_definition("reclamation", "Sorcery");
    spell_definition.rules = vec![rule];
    engine.state.players[0].graveyard = vec![
        test_instance(
            "first-permanent",
            test_definition("first-permanent", "Artifact"),
            "player-0",
        ),
        test_instance(
            "second-permanent",
            test_definition("second-permanent", "Enchantment"),
            "player-0",
        ),
    ];
    engine.state.stack.push(StackObject {
        id: "stack:reclamation".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("reclamation", spell_definition, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::from([(
            "castSourceZone".to_string(),
            Value::String("graveyard".to_string()),
        )]),
        targets: BTreeMap::from([(
            "targetGraveyardCard".to_string(),
            TargetRef::Card {
                instance_id: "first-permanent".to_string(),
            },
        )]),
    });

    designate_fixture_stack_targets(&mut engine);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("resolve the graveyard-cast original");
    assert!(engine.permanent_position("first-permanent").is_some());
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].targets["targetGraveyardCard"],
        TargetRef::Card {
            instance_id: "second-permanent".to_string(),
        }
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("resolve the copied spell");
    assert!(engine.permanent_position("second-permanent").is_some());
    assert!(engine.state.stack.is_empty());
}

#[test]
fn global_mana_value_destruction_preserves_lands_and_larger_permanents() {
    let mut engine = test_engine(2);
    let filter = json!({
        "kind": "and",
        "operands": [
            {
            "kind": "not",
            "operand": {
                "kind": "cardTypeContains",
                "value": "Land",
            },
            },
            {
                "kind": "compare",
                "operator": "<=",
                "left": {
                    "kind": "manaValueOf",
                    "object": { "kind": "candidate" },
                },
                "right": { "kind": "integer", "value": 1 },
            },
        ],
    });
    let mut cheap_artifact = test_definition("cheap-artifact", "Artifact");
    cheap_artifact.mana_cost = "{1}".to_string();
    let land = test_definition("land", "Land");
    let mut expensive_enchantment = test_definition("expensive-enchantment", "Enchantment");
    expensive_enchantment.mana_cost = "{2}".to_string();
    engine.state.players[0].battlefield = vec![
        test_instance("cheap-artifact", cheap_artifact, "player-0"),
        test_instance("land", land, "player-0"),
        test_instance("expensive-enchantment", expensive_enchantment, "player-0"),
    ];
    let mut cheap_creature = test_definition("cheap-creature", "Creature - Test");
    cheap_creature.mana_cost = "{B}".to_string();
    engine.state.players[1].battlefield =
        vec![test_instance("cheap-creature", cheap_creature, "player-1")];
    let spell = StackObject {
        id: "stack:pest-control".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "pest-control",
            test_definition("pest-control", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([{
                "kind": "destroyPermanent",
                "permanent": {
                    "kind": "eachPermanent",
                    "where": filter,
                },
            }]),
            &spell,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut RandomAi::seeded(1),
        )
        .expect("destroy matching permanents");

    let surviving_ids = engine.state.players[0]
        .battlefield
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(surviving_ids, vec!["land", "expensive-enchantment"]);
    assert!(engine.state.players[1].battlefield.is_empty());
}

#[test]
fn parsed_optional_sacrifice_draws_and_creates_a_treasure_when_performed() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Host".to_string(),
        type_line: "Creature - Halfling".to_string(),
        mana_cost: Some("{2}{B}{G}".to_string()),
        oracle_text: Some(
            "When Test Host enters, you may sacrifice another creature or artifact. If you do, draw a card and create a Treasure token."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the optional sacrifice trigger parses");
    assert!(rule_is_executable(&rule));

    let mut engine = test_engine(2);
    let host = test_instance(
        "test-host",
        test_definition("test-host", "Creature - Halfling"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![
        host.clone(),
        test_instance("fodder", test_definition("fodder", "Artifact"), "player-0"),
    ];
    engine.state.players[0].library = vec![test_instance(
        "drawn-card",
        test_definition("drawn-card", "Sorcery"),
        "player-0",
    )];
    let trigger = StackObject {
        id: "stack:test-host-trigger".to_string(),
        controller: "player-0".to_string(),
        card: host,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &rule["effects"],
            &trigger,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("perform the optional sacrifice and its follow-up effects");

    assert!(engine.permanent_position("test-host").is_some());
    assert!(engine.permanent_position("fodder").is_none());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "fodder")
    );
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "drawn-card")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.definition.name == "Treasure")
    );
}

#[test]
fn negate_targets_and_counters_only_a_noncreature_spell() {
    let mut engine = test_engine(2);
    let mut negate = test_definition("negate", "Instant");
    negate.name = "Negate".to_string();
    negate.mana_cost = "{1}{U}".to_string();
    negate.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetSpell",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "spells",
                    "where": {
                        "kind": "not",
                        "operand": {
                            "kind": "cardTypeContains",
                            "value": "Creature",
                        },
                    },
                },
            }],
        },
        "effects": [{
            "kind": "counterSpell",
            "spell": {
                "kind": "chosenTarget",
                "id": "targetSpell",
            },
        }],
    })];
    engine.state.players[0].hand = vec![test_instance("negate", negate, "player-0")];
    engine.state.players[0].battlefield = vec![
        mana_source("island-1", "Basic Land - Island", "{U}", None),
        mana_source("island-2", "Basic Land - Island", "{U}", None),
    ];
    let creature_spell = test_instance(
        "creature-spell",
        test_definition("creature-spell", "Creature"),
        "player-1",
    );
    let instant_spell = test_instance(
        "instant-spell",
        test_definition("instant-spell", "Instant"),
        "player-1",
    );
    let mut alexios_definition = test_definition(
        "alexios-deimos-of-kosmos",
        "Legendary Creature - Human Berserker",
    );
    alexios_definition.name = "Alexios, Deimos of Kosmos".to_string();
    engine.state.stack = vec![
        StackObject {
            id: "stack:alexios-trigger".to_string(),
            controller: "player-1".to_string(),
            card: test_instance("alexios", alexios_definition, "player-1"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("triggeredAbility".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        },
        StackObject {
            id: "stack:creature".to_string(),
            controller: "player-1".to_string(),
            card: creature_spell,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        },
        StackObject {
            id: "stack:instant".to_string(),
            controller: "player-1".to_string(),
            card: instant_spell,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: None,
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        },
    ];

    let actions = engine.legal_priority_actions(0);
    let negate_actions = actions
        .iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("negate")
        })
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(negate_actions.len(), 1);
    assert_eq!(
        negate_actions[0].targets.get("targetSpell"),
        Some(&TargetRef::StackObject {
            stack_id: "stack:instant".to_string(),
        })
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&negate_actions[0], &mut RandomAi::seeded(1))
        .expect("cast Negate");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve Negate");

    assert_eq!(engine.state.stack.len(), 2);
    assert_eq!(engine.state.stack[0].id, "stack:alexios-trigger");
    assert_eq!(engine.state.stack[1].id, "stack:creature");
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "instant-spell")
    );
}

#[test]
fn counter_spell_effect_cannot_counter_a_triggered_ability() {
    let mut engine = test_engine(2);
    let triggered_ability = StackObject {
        id: "stack:alexios-trigger".to_string(),
        controller: "player-1".to_string(),
        card: test_instance(
            "alexios",
            test_definition(
                "alexios-deimos-of-kosmos",
                "Legendary Creature - Human Berserker",
            ),
            "player-1",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine.state.stack.push(triggered_ability);
    let counter = StackObject {
        id: "stack:counterspell".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "counterspell",
            test_definition("counterspell", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetSpell".to_string(),
            TargetRef::StackObject {
                stack_id: "stack:alexios-trigger".to_string(),
            },
        )]),
    };

    engine
        .execute_effects(
            &json!([{
                "kind": "counterSpell",
                "spell": { "kind": "chosenTarget", "id": "targetSpell" },
            }]),
            &counter,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut RandomAi::seeded(1),
        )
        .expect("resolve Counterspell");

    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].id, "stack:alexios-trigger");
    assert!(engine.state.players[1].graveyard.is_empty());
}

#[test]
fn treasure_token_has_and_executes_its_intrinsic_mana_ability() {
    let mut engine = test_engine(2);
    let treasure_definition = crate::model::compile_named_token_definition("Treasure")
        .expect("token catalog loads")
        .expect("Treasure definition compiles");
    engine.state.players[0].battlefield =
        vec![test_instance("treasure", treasure_definition, "player-0")];
    assert!(mana_rule_supported(
        &engine.state.players[0].battlefield[0].definition.rules[0]
    ));
    assert_eq!(
        engine
            .mana_choices_for_permanent(&engine.state.players[0].battlefield[0], None, true, true,)
            .len(),
        5
    );

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("treasure")
                && action.decisions.get("manaProduced") == Some(&json!(["W"]))
        })
        .expect("white Treasure mana action");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("activate Treasure");

    assert!(engine.state.players[0].battlefield.is_empty());
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(engine.state.players[0].mana_pool[0].symbol, "W");
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "tokenCeasedToExist")
    );
}

#[test]
fn lotus_petal_makes_a_colored_spell_playable_and_is_sacrificed_for_payment() {
    let mut lotus_definition = test_definition("lotus-petal", "Artifact");
    lotus_definition.name = "Lotus Petal".to_string();
    lotus_definition.rules = no_lands_rules(
        "Lotus Petal",
        "Artifact",
        Some("{0}"),
        "{T}, Sacrifice this artifact: Add one mana of any color.",
    );
    let mut spell_definition = test_definition("black-spell", "Sorcery");
    spell_definition.name = "Black Spell".to_string();
    spell_definition.mana_cost = "{B}".to_string();
    spell_definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    })];

    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].battlefield =
        vec![test_instance("lotus-petal", lotus_definition, "player-0")];
    engine.state.players[0].hand = vec![test_instance("black-spell", spell_definition, "player-0")];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("black-spell")
                && action.payment_sources == ["lotus-petal"]
        })
        .expect("Lotus Petal should make the black spell immediately playable");
    assert!(
        cast.decisions["manaPayment"]
            .as_array()
            .is_some_and(|payments| {
                payments.iter().any(|payment| {
                    payment["sourceId"] == "lotus-petal"
                        && payment["mana"] == json!(["B"])
                        && payment["sacrificesSource"] == true
                })
            })
    );

    engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(1))
        .expect("cast using Lotus Petal");

    assert!(engine.state.players[0].battlefield.is_empty());
    assert_eq!(
        engine.state.players[0].graveyard[0].definition.name,
        "Lotus Petal"
    );
    assert!(engine.state.players[0].mana_pool.is_empty());
    assert_eq!(engine.state.stack[0].card.instance_id, "black-spell");
}

/// Replays batch-af01000576034cb1 / batch-06eb594845054354: an unimprinted
/// Chrome Mox produces no mana, yet ordered payments listed its empty
/// activation, whose receipt the executor rejects. Every offered payment
/// must execute, and none taps the Mox for nothing.
#[test]
fn an_unimprinted_chrome_mox_is_never_part_of_an_ordered_payment() {
    let card = |id: &str, name: &str, type_line: &str, cost: Option<&str>, text: &str| {
        let mut definition = test_definition(id, type_line);
        definition.name = name.to_string();
        definition.rules = no_lands_rules(name, type_line, cost, text);
        definition
    };
    let mox = || {
        card(
            "chrome-mox",
            "Chrome Mox",
            "Artifact",
            Some("{0}"),
            "Imprint — When this artifact enters, you may exile a nonartifact, nonland card from your hand.\n{T}: Add one mana of any of the exiled card's colors.",
        )
    };
    let island = || {
        card(
            "island",
            "Island",
            "Basic Land — Island",
            None,
            "({T}: Add {U}.)",
        )
    };
    let petal = || {
        card(
            "lotus-petal",
            "Lotus Petal",
            "Artifact",
            Some("{0}"),
            "{T}, Sacrifice this artifact: Add one mana of any color.",
        )
    };
    let city = || {
        card(
            "city-of-traitors",
            "City of Traitors",
            "Land",
            None,
            "When you play another land, sacrifice this land.\n{T}: Add {C}{C}.",
        )
    };
    let boards: [Vec<CardDefinition>; 2] = [vec![mox(), island()], vec![city(), mox(), petal()]];
    for board in boards {
        let mut spell = test_definition("blue-spell", "Sorcery");
        spell.mana_cost = "{U}".to_string();
        spell.rules = vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        })];
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.players[0].battlefield = board
            .into_iter()
            .map(|definition| {
                let id = definition.id.clone();
                test_instance(&id, definition, "player-0")
            })
            .collect();
        engine.state.players[0].hand = vec![test_instance("blue-spell", spell, "player-0")];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");

        let casts = engine
            .legal_priority_actions(0)
            .into_iter()
            .filter(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("blue-spell")
            })
            .collect::<Vec<_>>();
        assert!(!casts.is_empty(), "the blue spell is castable");
        for cast in casts {
            assert!(
                !cast
                    .payment_sources
                    .iter()
                    .any(|source| source == "chrome-mox"),
                "an empty Chrome Mox pays nothing: {:?}",
                cast.decisions["manaPayment"]
            );
            let mut copy = engine.clone();
            copy.apply_priority_action(&cast, &mut RandomAi::seeded(1))
                .unwrap_or_else(|error| panic!("{}: {error}", cast.label));
            assert_eq!(copy.state.stack.len(), 1);
        }
    }
}

#[test]
fn automatic_payment_taps_one_land_and_keeps_lotus_petal() {
    for land_type in ["Basic Land - Forest", "Land"] {
        let mut lotus_definition = test_definition("a-lotus-petal", "Artifact");
        lotus_definition.name = "Lotus Petal".to_string();
        lotus_definition.rules = no_lands_rules(
            "Lotus Petal",
            "Artifact",
            Some("{0}"),
            "{T}, Sacrifice this artifact: Add one mana of any color.",
        );
        let mut spell_definition = test_definition("one-drop", "Sorcery");
        spell_definition.mana_cost = "{1}".to_string();
        spell_definition.rules = vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        })];

        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.players[0].battlefield = vec![
            test_instance("a-lotus-petal", lotus_definition, "player-0"),
            mana_source("land-1", land_type, "{G}", None),
            mana_source("land-2", land_type, "{G}", None),
            mana_source("land-3", land_type, "{G}", None),
        ];
        engine.state.players[0].hand =
            vec![test_instance("one-drop", spell_definition, "player-0")];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");

        let casts = engine
            .legal_priority_actions(0)
            .into_iter()
            .filter(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("one-drop")
            })
            .collect::<Vec<_>>();
        let cast = casts.first().expect("the one-drop is castable");
        assert_eq!(
            cast.payment_sources.len(),
            1,
            "{land_type}: {:?}",
            casts.iter().map(|c| &c.payment_sources).collect::<Vec<_>>()
        );
        assert!(
            cast.payment_sources[0].starts_with("land-"),
            "{land_type}: {:?}",
            cast.payment_sources
        );

        engine
            .apply_priority_action(cast, &mut RandomAi::seeded(1))
            .expect("cast with automatic payment");
        let battlefield = &engine.state.players[0].battlefield;
        assert!(
            battlefield
                .iter()
                .any(|card| card.instance_id == "a-lotus-petal" && !card.tapped),
            "{land_type}: Lotus Petal stays untapped on the battlefield"
        );
        assert_eq!(
            battlefield.iter().filter(|card| card.tapped).count(),
            1,
            "{land_type}: exactly one land taps"
        );
        assert!(engine.state.players[0].mana_pool.is_empty());
    }
}

#[test]
fn automatic_payment_uses_ancient_tomb_when_needed_before_lotus_petal() {
    for (cost, tomb_taps, forests_tapped) in [("{4}", true, 2), ("{1}", false, 1)] {
        let mut tomb_definition = test_definition("a-ancient-tomb", "Land");
        tomb_definition.name = "Ancient Tomb".to_string();
        tomb_definition.rules = no_lands_rules(
            "Ancient Tomb",
            "Land",
            None,
            "{T}: Add {C}{C}. This land deals 2 damage to you.",
        );
        let mut lotus_definition = test_definition("a-lotus-petal", "Artifact");
        lotus_definition.name = "Lotus Petal".to_string();
        lotus_definition.rules = no_lands_rules(
            "Lotus Petal",
            "Artifact",
            Some("{0}"),
            "{T}, Sacrifice this artifact: Add one mana of any color.",
        );
        let mut spell_definition = test_definition("karn-like", "Sorcery");
        spell_definition.mana_cost = cost.to_string();
        spell_definition.rules = vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        })];

        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.players[0].battlefield = vec![
            test_instance("a-lotus-petal", lotus_definition, "player-0"),
            test_instance("a-ancient-tomb", tomb_definition, "player-0"),
            mana_source("forest-1", "Basic Land - Forest", "{G}", None),
            mana_source("forest-2", "Basic Land - Forest", "{G}", None),
        ];
        engine.state.players[0].hand =
            vec![test_instance("karn-like", spell_definition, "player-0")];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");

        let cast = engine
            .try_legal_priority_actions(0)
            .unwrap()
            .into_iter()
            .find(|action| {
                action.kind == ActionKind::CastSpell
                    && action.card_instance_id.as_deref() == Some("karn-like")
            })
            .unwrap_or_else(|| panic!("{cost}: castable with automatic payment"));
        assert!(
            !cast.payment_sources.contains(&"a-lotus-petal".to_string()),
            "{cost}: {:?}",
            cast.payment_sources
        );
        engine
            .apply_priority_action(&cast, &mut RandomAi::seeded(1))
            .expect("cast with automatic payment");
        let player = &engine.state.players[0];
        let tapped = |id: &str| {
            player
                .battlefield
                .iter()
                .any(|card| card.instance_id == id && card.tapped)
        };
        assert!(
            player
                .battlefield
                .iter()
                .any(|card| card.instance_id == "a-lotus-petal" && !card.tapped),
            "{cost}: Lotus Petal is kept"
        );
        assert_eq!(tapped("a-ancient-tomb"), tomb_taps, "{cost}");
        assert_eq!(
            ["forest-1", "forest-2"]
                .iter()
                .filter(|id| tapped(id))
                .count(),
            forests_tapped,
            "{cost}"
        );
        assert_eq!(player.life, if tomb_taps { 18 } else { 20 }, "{cost}");
        assert!(player.mana_pool.is_empty(), "{cost}");
    }
}

#[test]
fn lifelink_and_deathtouch_apply_to_damage_while_indestructible_survives_lethal_damage() {
    let mut engine = test_engine(2);
    let mut source = test_instance("source", test_definition("source", "Creature"), "player-0");
    source.definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "deathtouch" },
        }),
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "lifelink" },
        }),
    ];
    let mut target_definition = test_definition("target", "Creature");
    target_definition.power = Some("5".to_string());
    target_definition.toughness = Some("5".to_string());
    let target = test_instance("target", target_definition, "player-1");
    let mut indestructible = test_instance(
        "indestructible",
        test_definition("indestructible", "Creature"),
        "player-1",
    );
    indestructible.definition.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "indestructible" },
    })];
    engine.state.players[0].battlefield = vec![source];
    engine.state.players[1].battlefield = vec![target, indestructible];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .deal_damage(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            3,
            "source",
        )
        .expect("lifelink damage to player");
    assert_eq!(engine.state.players[0].life, 23);
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "target".to_string(),
            },
            1,
            "source",
        )
        .expect("deathtouch damage");
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "indestructible".to_string(),
            },
            2,
            "source",
        )
        .expect("deathtouch damage to indestructible");
    engine.check_state_based_actions();

    assert_eq!(engine.state.players[0].life, 26);
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .all(|card| card.instance_id != "target")
    );
    assert!(
        engine.state.players[1]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "indestructible")
    );
}

#[test]
fn multiversal_passage_chooses_a_basic_land_type_before_optional_life_payment() {
    let mut engine = test_engine(2);
    let mut passage = test_instance(
        "passage",
        test_definition("multiversal-passage", "Land"),
        "player-0",
    );
    passage.definition.name = "Multiversal Passage".to_string();
    passage.definition.rules = vec![json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": {
            "kind": "wouldEnterBattlefield",
            "object": { "kind": "self" }
        },
        "decisions": [
            {
                "id": "basicLandType",
                "kind": "chooseBasicLandType",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "options": ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            },
            {
                "id": "payTwoLife",
                "kind": "chooseWhetherToPay",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "cost": {
                    "kind": "payLife",
                    "amount": { "kind": "integer", "value": 2 }
                }
            }
        ],
        "replacement": [
            {
                "kind": "setBasicLandType",
                "object": { "kind": "self" },
                "decisionId": "basicLandType"
            },
            {
                "kind": "conditional",
                "condition": {
                    "kind": "not",
                    "operand": {
                        "kind": "costWasPaid",
                        "decisionId": "payTwoLife"
                    }
                },
                "then": [{
                    "kind": "setEnteringState",
                    "object": { "kind": "self" },
                    "tapped": true
                }]
            }
        ]
    })];

    engine
        .apply_enter_replacements(&mut passage, &mut PassageDecisionProvider)
        .expect("replacement choices apply");

    assert_eq!(passage.definition.type_line, "Land - Island");
    assert!(passage.tapped);
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(
        basic_land_mana(&passage.definition),
        vec![vec!["U".to_string()]]
    );
}

#[test]
fn cavern_of_souls_offers_creature_subtypes_from_oracle_type_lines() {
    struct EldraziDecisionProvider;

    impl DecisionProvider for EldraziDecisionProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            request
                .options
                .iter()
                .position(|action| action.label == "Choose Eldrazi")
                .ok_or_else(|| EngineError::new("Eldrazi must be offered as a creature type"))
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].library.push(test_instance(
        "eldrazi-creature",
        test_definition("eldrazi-creature", "Creature \u{2014} Eldrazi Drone"),
        "player-0",
    ));
    let mut cavern = test_instance(
        "cavern",
        test_definition("cavern-of-souls", "Land"),
        "player-0",
    );
    cavern.definition.name = "Cavern of Souls".to_string();
    cavern.definition.rules = vec![json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": {
            "kind": "wouldEnterBattlefield",
            "object": { "kind": "self" }
        },
        "decisions": [{
            "id": "chosenCreatureType",
            "kind": "chooseCreatureType"
        }],
        "replacement": [{
            "kind": "storeDecision",
            "decisionId": "chosenCreatureType"
        }]
    })];

    engine
        .apply_enter_replacements(&mut cavern, &mut EldraziDecisionProvider)
        .expect("Cavern creature-type choice applies");

    assert_eq!(
        stored_decision_value(&cavern.definition, "chosenCreatureType"),
        Some("Eldrazi")
    );
}

#[test]
fn self_dies_trigger_fires_only_when_its_source_dies() {
    let mut engine = test_engine(2);
    let mut sage_definition = test_definition("infestation-sage", "Creature - Elf Warlock");
    sage_definition.power = Some("1".to_string());
    sage_definition.toughness = Some("1".to_string());
    sage_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentDied",
            "object": { "kind": "self" }
        },
        "effects": [{
            "kind": "createTokens",
            "controller": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "quantity": { "kind": "integer", "value": 1 },
            "token": {
                "types": ["Creature"],
                "subtypes": ["Insect"],
                "colors": ["Black", "Green"],
                "power": 1,
                "toughness": 1,
                "abilities": [{ "kind": "flying" }]
            }
        }]
    })];
    engine.state.stack.push(StackObject {
        id: "stack:infestation-sage".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("infestation-sage", sage_definition, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Infestation Sage resolves");

    assert!(engine.state.stack.is_empty());
    assert_eq!(engine.state.players[0].battlefield.len(), 1);
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.is_token)
            .count(),
        0,
        "a permanentDied trigger must not fire as an enter-battlefield trigger"
    );

    engine.state.players[0].battlefield.push(test_instance(
        "other-creature",
        test_definition("other-creature", "Creature - Rat"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("other-creature", "destroyed")
        .expect("another creature dies");
    assert!(
        engine.state.stack.is_empty(),
        "a self permanentDied trigger must not fire for another permanent"
    );

    engine
        .move_permanent_to_graveyard("infestation-sage", "destroyed")
        .expect("Infestation Sage dies");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Infestation Sage death trigger resolves");

    let insects = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.is_token && card.definition.type_line.contains("Insect"))
        .count();
    assert_eq!(insects, 1);
}

#[test]
fn sekkuar_creates_a_hasty_graveborn_for_another_nontoken_creature_death() {
    let mut engine = test_engine(2);
    let mut sekkuar = test_instance(
        "sekkuar",
        test_definition("sekkuar", "Legendary Creature - Orc Shaman"),
        "player-0",
    );
    sekkuar.definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentDied",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "excludeSource": true,
            "nontoken": true
        },
        "effects": [{
            "kind": "createTokens",
            "controller": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "quantity": { "kind": "integer", "value": 1 },
            "token": {
                "types": ["Creature"],
                "subtypes": ["Graveborn"],
                "power": 3,
                "toughness": 1,
                "abilities": [{ "kind": "haste" }]
            }
        }]
    })];
    engine.state.players[0].battlefield = vec![
        sekkuar,
        test_instance(
            "victim",
            test_definition("victim", "Creature - Elf"),
            "player-0",
        ),
    ];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("victim", "sacrificed")
        .expect("creature moves to graveyard");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("Sek'Kuar trigger resolves");

    let graveborn = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.type_line.contains("Graveborn"))
        .expect("Graveborn token exists");
    assert!(graveborn.definition.is_token);
    assert!(has_keyword(&graveborn.definition, "haste"));
    assert_eq!(graveborn.definition.power.as_deref(), Some("3"));
    assert_eq!(graveborn.definition.toughness.as_deref(), Some("1"));
}

#[test]
fn attached_permanent_attack_trigger_uses_the_equipped_attacker() {
    let mut engine = test_engine(2);
    let attacker = test_instance(
        "attacker",
        test_definition("attacker", "Creature - Soldier"),
        "player-0",
    );
    let mut equipment = test_instance(
        "equipment",
        test_definition("equipment", "Artifact - Equipment"),
        "player-0",
    );
    equipment.attached_to = Some("attacker".to_string());
    equipment.definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "attachedPermanentDeclaredAttacker" },
        "effects": [{
            "kind": "createTokens",
            "controller": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "quantity": { "kind": "integer", "value": 1 },
            "token": {
                "colors": ["white"],
                "types": ["Creature"],
                "subtypes": ["Angel"],
                "power": 4,
                "toughness": 4,
                "abilities": [{ "kind": "flying" }]
            }
        }]
    })];
    engine.state.players[0].battlefield = vec![attacker, equipment];

    engine.enqueue_declared_attacker_triggers(&["attacker".to_string()]);

    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].decisions["triggeringPermanentId"],
        "attacker"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("equipment attack trigger resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.definition.type_line.contains("Angel"))
    );
}

#[test]
fn spell_cast_trigger_can_filter_by_distinct_color_count() {
    let mut engine = test_engine(2);
    let mut tome = test_instance("tome", test_definition("tome", "Artifact"), "player-0");
    tome.definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "spellCast",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "where": {
                "kind": "compare",
                "operator": ">",
                "left": {
                    "kind": "colorCountOf",
                    "object": { "kind": "candidate" }
                },
                "right": { "kind": "integer", "value": 1 }
            }
        },
        "effects": [{
            "kind": "drawCards",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "count": { "kind": "integer", "value": 1 }
        }]
    })];
    engine.state.players[0].battlefield = vec![tome];
    let mut multicolored_spell = test_definition("spell", "Sorcery");
    multicolored_spell.mana_cost = "{W}{U}".to_string();

    engine.enqueue_spell_cast_triggers("player-0", &multicolored_spell, &BTreeMap::new());

    assert_eq!(engine.state.stack.len(), 1);
}

#[test]
fn static_permission_allows_playing_a_land_from_graveyard() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut explorer = test_instance(
        "explorer",
        test_definition("explorer", "Creature - Elf Scout"),
        "player-0",
    );
    explorer.definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" }
        },
        "modifiers": [{
            "kind": "playLandsFromGraveyard",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            }
        }]
    })];
    let mut graveyard_land = test_instance(
        "graveyard-land",
        test_definition("graveyard-land", "Enchantment Land - Urza's Saga"),
        "player-0",
    );
    graveyard_land.counters.insert("lore".to_string(), 3);
    graveyard_land.counters.insert("stun".to_string(), 1);
    graveyard_land.tapped = true;
    graveyard_land.damage_marked = 4;
    graveyard_land.power_modifier = 2;
    graveyard_land.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield = vec![explorer];
    engine.state.players[0].graveyard = vec![graveyard_land];

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::PlayLand
                && action.card_instance_id.as_deref() == Some("graveyard-land")
                && action.decisions["castSourceZone"] == "graveyard"
        })
        .expect("graveyard land play is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("graveyard land is played");

    let returned = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "graveyard-land")
        .expect("Urza's Saga enters as a new game object");
    assert_eq!(returned.counters, BTreeMap::from([("lore".to_string(), 1)]));
    assert!(!returned.tapped);
    assert_eq!(returned.damage_marked, 0);
    assert_eq!(returned.power_modifier, 0);
    assert!(!returned.flags.contains_key("attacking"));
    assert!(engine.state.players[0].graveyard.is_empty());
}

#[test]
fn graveyard_reanimation_resets_the_old_permanent_before_adding_requested_counters() {
    let mut engine = test_engine(2);
    let mut returned = test_instance(
        "returned-creature",
        test_definition("returned-creature", "Creature - Wizard"),
        "player-0",
    );
    returned.counters.insert("+1/+1".to_string(), 4);
    returned.counters.insert("stun".to_string(), 1);
    returned.tapped = true;
    returned.damage_marked = 3;
    returned.power_modifier = 5;
    returned.toughness_modifier = -2;
    returned.flags.insert("attacking".to_string(), true);
    engine.state.players[0].graveyard.push(returned);
    let stack_object = StackObject {
        id: "stack:reanimate".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "reanimation-source",
            test_definition("reanimation-source", "Creature"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &json!({
                "kind": "moveCards",
                "cards": {
                    "kind": "cardsInZone",
                    "zone": { "kind": "graveyard", "player": { "kind": "abilityController" } },
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
                "to": {
                    "kind": "battlefield",
                    "player": { "kind": "abilityController" },
                    "tapped": false,
                    "enterWithCounters": [{
                        "counter": "finality",
                        "count": { "kind": "integer", "value": 1 },
                    }],
                },
            }),
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the card returns from the graveyard");

    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "returned-creature")
        .expect("the returned card is on the battlefield");
    assert_eq!(
        permanent.counters,
        BTreeMap::from([("finality".to_string(), 1)])
    );
    assert!(!permanent.tapped);
    assert_eq!(permanent.damage_marked, 0);
    assert_eq!(permanent.power_modifier, 0);
    assert_eq!(permanent.toughness_modifier, 0);
    assert!(!permanent.flags.contains_key("attacking"));
}

#[test]
fn another_land_play_trigger_ignores_its_source_but_observes_a_later_land() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].hand.clear();

    let mut watcher_definition = test_definition("land-watcher", "Land");
    watcher_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "landPlayed",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "excludeSource": true
        },
        "effects": [{
            "kind": "sacrificePermanent",
            "permanent": { "kind": "self" }
        }]
    })];
    engine.state.players[0].hand = vec![
        test_instance("land-watcher", watcher_definition, "player-0"),
        test_instance(
            "later-land",
            test_definition("later-land", "Basic Land - Forest"),
            "player-0",
        ),
    ];

    let play_watcher = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("land-watcher"))
        .expect("the trigger-bearing land can be played");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&play_watcher, &mut EmeritusDecisionProvider)
        .expect("the trigger-bearing land is played");

    assert!(engine.state.stack.is_empty());
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "land-watcher")
    );

    engine.state.turn_number += 1;
    let play_later_land = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("later-land"))
        .expect("the later land can be played on the next turn");
    engine
        .apply_priority_action(&play_later_land, &mut EmeritusDecisionProvider)
        .expect("the later land is played");

    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the land-play trigger resolves");
    assert!(
        !engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "land-watcher")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "land-watcher")
    );
}

#[test]
fn power_of_a_chosen_target_is_evaluated_during_resolution() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut creature_definition = test_definition("creature", "Creature - Giant");
    creature_definition.power = Some("3".to_string());
    creature_definition.toughness = Some("3".to_string());
    let creature = test_instance("creature", creature_definition, "player-0");
    let mut bulk_up_definition = test_definition("bulk-up", "Instant");
    bulk_up_definition.name = "Bulk Up".to_string();
    bulk_up_definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetCreature",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": { "kind": "cardTypeContains", "value": "Creature" }
                }
            }]
        },
        "effects": [{
            "kind": "modifyPowerToughness",
            "object": { "kind": "chosenTarget", "id": "targetCreature" },
            "power": {
                "kind": "powerOf",
                "object": { "kind": "chosenTarget", "id": "targetCreature" }
            },
            "toughness": { "kind": "integer", "value": 0 },
            "duration": { "kind": "untilEndOfCurrentTurn" }
        }]
    })];
    engine.state.players[0].battlefield = vec![creature];
    engine.state.players[0].hand = vec![test_instance("bulk-up", bulk_up_definition, "player-0")];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("bulk-up")
                && action.targets["targetCreature"]
                    == TargetRef::Permanent {
                        instance_id: "creature".to_string(),
                    }
        })
        .expect("Bulk Up can target the creature");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("Bulk Up is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Bulk Up resolves");

    let creature = &engine.state.players[0].battlefield[0];
    assert_eq!(creature.power_modifier, 3);
    assert_eq!(engine.current_power(creature), 6);
}

#[test]
fn self_leave_trigger_can_require_the_graveyard_destination() {
    let mut engine = test_engine(2);
    let mut wellspring = test_instance(
        "wellspring",
        test_definition("wellspring", "Artifact"),
        "player-0",
    );
    wellspring.definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentLeftBattlefield",
            "object": { "kind": "self" },
            "destination": "graveyard"
        },
        "effects": [{
            "kind": "drawCards",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "count": { "kind": "integer", "value": 1 }
        }]
    })];
    engine.state.players[0].battlefield = vec![wellspring];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("wellspring", "destroyed")
        .expect("Wellspring moves to graveyard");

    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(
        engine.state.stack[0].decisions["leftBattlefieldDestination"],
        "graveyard"
    );
}

#[test]
fn self_counter_effects_execute_after_a_sacrifice_cost() {
    let mut engine = test_engine(2);
    let mut scarland = test_instance(
        "scarland",
        test_definition("scarland-thrinax", "Creature - Lizard"),
        "player-0",
    );
    scarland.summoning_sick = false;
    scarland.definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{
            "kind": "sacrificePermanent",
            "permanent": {
                "kind": "chosenTarget",
                "id": "sacrificeCreature",
            },
        }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "sacrificeCreature",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "controller": {
                        "kind": "controllerOf",
                        "object": { "kind": "self" },
                    },
                    "where": {
                        "kind": "cardTypeContains",
                        "value": "Creature",
                    },
                },
            }],
        },
        "effects": [{
            "kind": "putCounters",
            "permanent": { "kind": "self" },
            "counter": "+1/+1",
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let fodder = test_instance("fodder", test_definition("fodder", "Creature"), "player-0");
    engine.state.players[0].battlefield = vec![scarland, fodder];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("scarland")
                && action.targets.get("sacrificeCreature")
                    == Some(&TargetRef::Permanent {
                        instance_id: "fodder".to_string(),
                    })
        })
        .expect("Scarland sacrifice activation");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("activate Scarland");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve Scarland");

    assert_eq!(engine.state.players[0].battlefield[0].counters["+1/+1"], 1);
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "fodder")
    );
}

#[test]
fn fetch_land_activation_pays_its_costs_and_finds_either_named_land_subtype() {
    let mut engine = test_engine(2);
    let mut fetch_land_definition = test_definition("fetch-land", "Land");
    fetch_land_definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [
            { "kind": "tap", "object": { "kind": "self" } },
            {
                "kind": "payLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 }
            },
            { "kind": "sacrificePermanent", "permanent": { "kind": "self" } }
        ],
        "effects": [
            {
                "kind": "chooseCards",
                "id": "searchedCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "minimum": 0,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "library",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } }
                    },
                    "where": {
                        "kind": "or",
                        "operands": [
                            { "kind": "subtypeContains", "value": "Island" },
                            { "kind": "subtypeContains", "value": "Swamp" }
                        ]
                    }
                }
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
                "to": {
                    "kind": "battlefield",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "tapped": false
                }
            },
            {
                "kind": "shuffleZone",
                "zone": {
                    "kind": "library",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } }
                }
            }
        ]
    })];
    let mut fetch_land = test_instance("fetch-land", fetch_land_definition, "player-0");
    fetch_land.summoning_sick = false;
    engine.state.players[0].battlefield = vec![fetch_land];
    engine.state.players[0].library = vec![
        test_instance(
            "eligible-island",
            test_definition("eligible-island", "Land - Island"),
            "player-0",
        ),
        test_instance(
            "ineligible-ancient-tomb",
            test_definition("Ancient Tomb", "Land"),
            "player-0",
        ),
        test_instance(
            "ineligible-forest",
            test_definition("ineligible-forest", "Land - Forest"),
            "player-0",
        ),
    ];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("fetch-land")
        })
        .expect("fetch-land activation is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("fetch-land costs are payable");

    assert_eq!(engine.state.players[0].life, 19);
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "fetch-land")
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("fetch-land search resolves");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "eligible-island")
    );
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "ineligible-forest")
    );
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "ineligible-ancient-tomb")
    );
}

#[test]
fn counter_then_token_quantity_uses_the_updated_source_counter() {
    let mut engine = test_engine(2);
    let mut assemble = test_instance(
        "assemble",
        test_definition("assemble-the-legion", "Enchantment"),
        "player-0",
    );
    assemble.definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "stepBegan",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" },
            },
            "step": "upkeep",
        },
        "effects": [
            {
                "kind": "putCounters",
                "permanent": { "kind": "self" },
                "counter": "muster",
                "count": { "kind": "integer", "value": 1 },
            },
            {
                "kind": "createTokens",
                "controller": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "quantity": {
                    "kind": "countCounters",
                    "object": { "kind": "self" },
                    "counter": "muster",
                },
                "token": {
                    "power": 1,
                    "toughness": 1,
                    "types": ["Creature"],
                    "subtypes": ["Soldier"],
                    "abilities": [{ "kind": "haste" }],
                },
            },
        ],
    })];
    engine.state.players[0].battlefield = vec![assemble];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("explicit positive fixture admission");

    engine.enqueue_step_triggers("upkeep");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve Assemble the Legion");

    assert_eq!(engine.state.players[0].battlefield[0].counters["muster"], 1);
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.is_token)
            .count(),
        1
    );
}

#[test]
fn day_of_judgment_casts_without_targets_and_destroys_every_players_creatures() {
    let mut engine = test_engine(3);
    let mut judgment = test_definition("day-of-judgment", "Sorcery");
    judgment.name = "Day of Judgment".to_string();
    judgment.mana_cost = "{2}{W}{W}".to_string();
    judgment.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "destroyPermanent",
            "permanent": {
                "kind": "eachPermanent",
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
        }],
    })];
    engine.state.players[0].hand = vec![test_instance("judgment", judgment, "player-0")];
    engine.state.players[0].mana_pool = ["W", "W", "C", "C"]
        .iter()
        .map(|symbol| FloatingMana {
            spend_restriction: None,
            symbol: (*symbol).to_string(),
        })
        .collect();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("judgment")
        })
        .expect("Day of Judgment is castable with no creatures and enough mana");
    assert!(action.targets.is_empty());
    assert!(action.target_order.is_empty());

    for player_index in 0..3 {
        let player_id = format!("player-{player_index}");
        engine.state.players[player_index].battlefield = vec![test_instance(
            &format!("creature-{player_index}"),
            test_definition(&format!("creature-{player_index}"), "Creature"),
            &player_id,
        )];
    }
    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut provider)
        .expect("Day of Judgment is cast");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Day of Judgment resolves");

    assert!(
        engine
            .state
            .players
            .iter()
            .all(|player| player.battlefield.is_empty())
    );
    for player_index in 0..3 {
        assert!(
            engine.state.players[player_index]
                .graveyard
                .iter()
                .any(|card| card.instance_id == format!("creature-{player_index}"))
        );
    }
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "judgment")
    );
}

#[test]
fn spell_self_exile_instruction_moves_card_to_exile_after_resolution() {
    let mut engine = test_engine(2);
    let mut revival = test_definition("spirit-water-revival", "Sorcery");
    revival.name = "Spirit Water Revival".to_string();
    revival.rules = vec![
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [],
        }),
        json!({
            "kind": "rulesMarker",
            "source": { "kind": "self" },
            "text": "Exile Spirit Water Revival.",
            "exileAfterResolution": true,
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("spirit-water-revival", revival, "player-0")];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("spirit-water-revival")
        })
        .expect("Spirit Water Revival is castable");
    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut provider)
        .expect("Spirit Water Revival is cast");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Spirit Water Revival resolves");

    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "spirit-water-revival")
    );
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .all(|card| card.instance_id != "spirit-water-revival")
    );
}

#[test]
fn variable_combat_bonus_uses_cast_x_and_grants_both_keywords() {
    let mut engine = test_engine(2);
    let mut confrontation = test_definition("frantic-confrontation", "Instant");
    confrontation.name = "Frantic Confrontation".to_string();
    confrontation.mana_cost = "{X}{R}".to_string();
    confrontation.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [
                {
                    "id": "xValue",
                    "kind": "chooseNumber",
                    "minimum": 0,
                },
                {
                    "id": "targetCreature",
                    "kind": "chooseTargets",
                    "minimum": 1,
                    "maximum": 1,
                    "candidates": {
                        "kind": "permanents",
                        "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    },
                },
            ],
        },
        "effects": [
            {
                "kind": "modifyPowerToughness",
                "object": { "kind": "chosenTarget", "id": "targetCreature" },
                "power": { "kind": "decisionResult", "decisionId": "xValue" },
                "toughness": 0,
                "duration": { "kind": "untilEndOfCurrentTurn" },
            },
            {
                "kind": "grantKeyword",
                "object": { "kind": "chosenTarget", "id": "targetCreature" },
                "keyword": "firstStrike",
                "duration": { "kind": "untilEndOfCurrentTurn" },
            },
            {
                "kind": "grantKeyword",
                "object": { "kind": "chosenTarget", "id": "targetCreature" },
                "keyword": "trample",
                "duration": { "kind": "untilEndOfCurrentTurn" },
            },
        ],
    })];
    engine.state.players[0].hand = vec![test_instance(
        "frantic-confrontation",
        confrontation,
        "player-0",
    )];
    engine.state.players[0].battlefield = vec![test_instance(
        "target-creature",
        test_definition("target-creature", "Creature"),
        "player-0",
    )];
    engine.state.players[0].mana_pool = ["R", "C", "C"]
        .iter()
        .map(|symbol| FloatingMana {
            spend_restriction: None,
            symbol: (*symbol).to_string(),
        })
        .collect();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let actions = engine.legal_priority_actions(0);
    let action = actions
        .iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("frantic-confrontation")
                && action.decisions.get("xValue") == Some(&Value::from(2))
        })
        .cloned()
        .unwrap_or_else(|| panic!("Frantic Confrontation actions: {actions:#?}"));
    let mut provider = EmeritusDecisionProvider;
    engine
        .apply_priority_action(&action, &mut provider)
        .expect("Frantic Confrontation is cast");
    engine
        .resolve_top_stack(&mut provider)
        .expect("Frantic Confrontation resolves");

    let target = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "target-creature")
        .expect("target creature remains on the battlefield");
    assert_eq!(engine.current_power(target), 4);
    assert!(engine.permanent_has_keyword(target, "firstStrike"));
    assert!(engine.permanent_has_keyword(target, "trample"));
}

#[test]
fn creature_entered_during_combat_trigger_ignores_main_phase_entries() {
    let mut engine = test_engine(2);
    let mut blue_spirit = test_definition("the-blue-spirit", "Creature - Spirit");
    blue_spirit.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentEntered",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": {
                "kind": "and",
                "operands": [
                    { "kind": "cardTypeContains", "value": "Creature" },
                    { "kind": "not", "operand": { "kind": "isToken" } },
                ],
            },
            "duringCombat": true,
        },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": 1,
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("the-blue-spirit", blue_spirit, "player-0")];
    engine.state.players[0].library = vec![test_instance(
        "drawn-card",
        test_definition("drawn-card", "Sorcery"),
        "player-0",
    )];
    let entrant = test_instance(
        "entering-creature",
        test_definition("entering-creature", "Creature"),
        "player-0",
    );

    engine.state.step = GameStep::PrecombatMain;
    engine.enqueue_enter_battlefield_triggers(&entrant);
    assert!(engine.state.stack.is_empty());

    engine.state.step = GameStep::DeclareAttackers;
    engine.enqueue_enter_battlefield_triggers(&entrant);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("combat entry trigger resolves");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "drawn-card")
    );
}

fn prepare_spell_rule() -> Value {
    json!({
        "kind": "prepareSpell",
        "spell": {
            "id": "ancestral-recall",
            "name": "Ancestral Recall",
            "typeLine": "Instant",
            "manaCost": "{U}",
            "rules": [{
                "kind": "spellAbility",
                "source": { "kind": "self" },
                "declaration": {
                    "kind": "castingDeclaration",
                    "decisions": [{
                        "id": "targetPlayer",
                        "kind": "chooseTargets",
                        "minimum": 1,
                        "maximum": 1,
                        "candidates": { "kind": "players" }
                    }]
                },
                "effects": [{
                    "kind": "drawCards",
                    "player": { "kind": "chosenTarget", "id": "targetPlayer" },
                    "count": 3
                }]
            }]
        }
    })
}

fn emeritus_definition(include_attack_trigger: bool) -> CardDefinition {
    let mut rules = vec![
        json!({
            "kind": "replacementEffect",
            "source": { "kind": "self" },
            "event": {
                "kind": "wouldEnterBattlefield",
                "object": { "kind": "self" }
            },
            "replacement": [{
                "kind": "setPrepared",
                "object": { "kind": "self" },
                "value": true
            }]
        }),
        prepare_spell_rule(),
    ];
    if include_attack_trigger {
        rules.push(json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "declaredAttacker",
                "object": { "kind": "self" }
            },
            "effects": [{
                "kind": "optionalAction",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "action": {
                    "kind": "exileCards",
                    "count": 8,
                    "from": {
                        "kind": "graveyard",
                        "player": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" }
                        }
                    }
                },
                "onPerformed": [{
                    "kind": "setPrepared",
                    "object": { "kind": "self" },
                    "value": true
                }]
            }]
        }));
    }
    CardDefinition {
        mana_cost: "{0}".to_string(),
        name: "Emeritus of Ideation".to_string(),
        power: Some("5".to_string()),
        rules,
        toughness: Some("5".to_string()),
        ..test_definition("emeritus-of-ideation", "Creature - Human Wizard")
    }
}

/// Feature: Casting a preparation permanent never declares the linked spell's target.
#[test]
fn preparation_permanent_cast_creates_a_separate_prepared_spell_copy() {
    let mut engine = test_engine(2);
    let emeritus = test_instance("emeritus", emeritus_definition(false), "player-0");
    engine.state.players[0].hand = vec![emeritus.clone()];
    engine.state.players[0].battlefield = vec![test_instance(
        "island",
        test_definition("island", "Basic Land - Island"),
        "player-0",
    )];

    let declarations = engine
        .declarations_for_card(&emeritus.definition, "player-0")
        .expect("the permanent declaration is executable");
    assert_eq!(declarations.len(), 1);
    assert!(declarations[0].targets.is_empty());

    let cast = LegalAction {
        id: "cast:hand:emeritus:0".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast Emeritus of Ideation from hand".to_string(),
        card_instance_id: Some("emeritus".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([
            (
                "castSourceZone".to_string(),
                Value::String("hand".to_string()),
            ),
            ("manaPayment".to_string(), Value::Array(Vec::new())),
        ]),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    };
    let mut provider = EmeritusDecisionProvider;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("the permanent is cast");
    assert!(engine.state.stack[0].targets.is_empty());
    engine
        .resolve_top_stack(&mut provider)
        .expect("the permanent resolves");

    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "emeritus")
        .expect("Emeritus is on the battlefield");
    assert_eq!(permanent.flags.get("prepared"), Some(&true));
    let prepared_copy = engine.state.players[0]
        .exile
        .iter()
        .find(|card| card.definition.name == "Ancestral Recall")
        .expect("the prepare spell copy is in exile");
    assert!(is_spell_copy(prepared_copy));
    let prepared_copy_id = prepared_copy.instance_id.clone();

    let prepared_casts = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(prepared_copy_id.as_str())
        })
        .collect::<Vec<_>>();
    assert_eq!(prepared_casts.len(), 2);
    assert!(
        prepared_casts
            .iter()
            .all(|action| action.targets.contains_key("targetPlayer"))
    );
    let cast_copy = prepared_casts
        .into_iter()
        .find(|action| {
            action.targets.get("targetPlayer")
                == Some(&TargetRef::Player {
                    player_id: "player-0".to_string(),
                })
        })
        .expect("the prepare spell can target its controller");
    engine
        .apply_priority_action(&cast_copy, &mut provider)
        .expect("the prepare spell copy is cast");

    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "emeritus")
        .expect("Emeritus remains on the battlefield");
    assert_eq!(permanent.flags.get("prepared"), Some(&false));
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .all(|card| card.instance_id != prepared_copy_id)
    );
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .map(|object| object.card.definition.name.as_str()),
        Some("Ancestral Recall")
    );
}

/// Feature: Emeritus pays its optional eight-card attack instruction during trigger resolution.
#[test]
fn emeritus_attack_trigger_exiles_exactly_eight_then_prepares() {
    let mut engine = test_engine(2);
    let emeritus = test_instance("emeritus", emeritus_definition(true), "player-0");
    engine.state.players[0].battlefield = vec![emeritus];
    engine.state.players[0].graveyard = (0..8)
        .map(|index| {
            test_instance(
                &format!("graveyard-card-{index}"),
                test_definition(&format!("graveyard-card-{index}"), "Sorcery"),
                "player-0",
            )
        })
        .collect();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .run_combat(&mut EmeritusDecisionProvider)
        .expect("combat and the attack trigger resolve");

    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "emeritus")
        .expect("Emeritus survives combat");
    assert_eq!(permanent.flags.get("prepared"), Some(&true));
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(
        engine.state.players[0]
            .exile
            .iter()
            .filter(|card| !is_spell_copy(card))
            .count(),
        8
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.definition.name == "Ancestral Recall")
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "cardsExiled")
    );
}

#[test]
fn prepared_spell_permission_follows_the_permanents_current_controller() {
    let mut engine = test_engine(2);
    let mut emeritus = test_instance("emeritus", emeritus_definition(false), "player-0");
    emeritus.flags.insert("prepared".to_string(), true);
    engine.state.players[0].battlefield = vec![emeritus];
    engine
        .ensure_prepared_spell_copy("emeritus")
        .expect("prepared spell copy is created");
    let copy_id = engine.state.players[0].exile[0].instance_id.clone();
    engine.state.players[0].mana_pool.push(FloatingMana {
        spend_restriction: None,
        symbol: "U".to_string(),
    });

    assert!(engine.legal_priority_actions(0).iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some(copy_id.as_str())
    }));

    let mut controlled = engine.state.players[0].battlefield.remove(0);
    controlled.controller = "player-1".to_string();
    engine.state.players[1].battlefield.push(controlled);
    engine.state.players[1].mana_pool.push(FloatingMana {
        spend_restriction: None,
        symbol: "U".to_string(),
    });

    assert!(engine.legal_priority_actions(0).iter().all(|action| {
        action.kind != ActionKind::CastSpell
            || action.card_instance_id.as_deref() != Some(copy_id.as_str())
    }));
    assert!(engine.legal_priority_actions(1).iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some(copy_id.as_str())
    }));
}

#[test]
fn prepared_spell_copy_ceases_while_phased_out_and_returns_on_phase_in() {
    let mut engine = test_engine(2);
    let mut emeritus = test_instance("emeritus", emeritus_definition(false), "player-0");
    emeritus.flags.insert("prepared".to_string(), true);
    engine.state.players[0].battlefield = vec![emeritus];
    engine
        .ensure_prepared_spell_copy("emeritus")
        .expect("prepared spell copy is created");
    assert_eq!(engine.state.players[0].exile.len(), 1);

    engine.phase_out_permanent("emeritus");
    assert!(engine.state.players[0].exile.is_empty());
    assert!(
        engine
            .state
            .permissions
            .iter()
            .all(|permission| { value_kind(permission) != Some("preparedSpellPermission") })
    );
    assert_eq!(
        engine.state.players[0].battlefield[0].flags.get("prepared"),
        Some(&true)
    );

    engine
        .start_turn(&mut RandomAi::seeded(1))
        .expect("prepared permanent phases in");
    assert_eq!(engine.state.players[0].exile.len(), 1);
    assert!(engine.state.permissions.iter().any(|permission| {
        value_kind(permission) == Some("preparedSpellPermission")
            && permission["sourceCardInstanceId"].as_str() == Some("emeritus")
    }));
}

#[test]
fn preparing_twice_does_not_create_a_second_spell_copy() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance(
        "emeritus",
        emeritus_definition(false),
        "player-0",
    )];

    engine
        .set_permanent_prepared("emeritus", true)
        .expect("first prepare succeeds");
    engine
        .set_permanent_prepared("emeritus", true)
        .expect("second prepare is ignored");

    assert_eq!(engine.state.players[0].exile.len(), 1);
    assert_eq!(
        engine
            .state
            .permissions
            .iter()
            .filter(|permission| value_kind(permission) == Some("preparedSpellPermission"))
            .count(),
        1
    );
}

#[test]
fn delayed_next_spell_trigger_is_consumed_and_copies_the_cast_spell() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "palette",
        test_definition("striking-palette", "Sorcery"),
        "player-0",
    );
    let spell_definition = test_definition("test-instant", "Instant");
    let spell = test_instance("test-instant", spell_definition.clone(), "player-0");
    engine.state.stack.push(StackObject {
        id: "stack:original".to_string(),
        controller: "player-0".to_string(),
        card: spell,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine.state.rule_modifiers.push(json!({
        "kind": "delayedSpellCastTrigger",
        "playerId": "player-0",
        "where": {
            "kind": "or",
            "operands": [
                { "kind": "cardTypeContains", "value": "Instant" },
                { "kind": "cardTypeContains", "value": "Sorcery" },
            ],
        },
        "effects": [{
            "kind": "copyStackItem",
            "object": { "kind": "triggeringStackObject" },
            "controller": { "kind": "abilityController" },
            "mayChooseNewTargets": true,
        }],
        "sourceCard": source,
        "expiresAfterTurn": engine.state.turn_number,
    }));

    engine.enqueue_spell_cast_triggers("player-0", &spell_definition, &BTreeMap::new());
    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| { value_kind(modifier) != Some("delayedSpellCastTrigger") })
    );
    assert_eq!(engine.state.stack.len(), 2);

    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("delayed trigger resolves");
    assert_eq!(
        engine
            .state
            .stack
            .iter()
            .filter(|object| is_spell_copy(&object.card))
            .count(),
        1
    );
}

#[test]
fn delayed_step_trigger_is_consumed_and_resolves_its_effects() {
    let mut engine = test_engine(2);
    let source = test_instance(
        "delayed-source",
        test_definition("delayed-source", "Artifact"),
        "player-0",
    );
    let hand_size = engine.state.players[0].hand.len();
    engine.state.rule_modifiers.push(json!({
        "kind": "delayedStepTrigger",
        "step": "upkeep",
        "controllerId": "player-0",
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "abilityController" },
            "count": { "kind": "integer", "value": 1 },
        }],
        "sourceCard": source,
    }));

    engine.enqueue_step_triggers("upkeep");
    assert!(
        engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| { value_kind(modifier) != Some("delayedStepTrigger") })
    );
    assert_eq!(engine.state.stack.len(), 1);

    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("delayed upkeep draw resolves");
    assert_eq!(engine.state.players[0].hand.len(), hand_size + 1);
}

#[test]
fn prepared_spell_copy_ceases_when_its_source_leaves_the_battlefield() {
    let mut engine = test_engine(2);
    let mut emeritus = test_instance("emeritus", emeritus_definition(false), "player-0");
    emeritus.flags.insert("prepared".to_string(), true);
    engine.state.players[0].battlefield = vec![emeritus];
    engine
        .ensure_prepared_spell_copy("emeritus")
        .expect("prepared spell copy is created");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("emeritus", "destroyed")
        .expect("source leaves the battlefield");

    assert!(engine.state.players[0].exile.is_empty());
    assert!(
        engine
            .state
            .permissions
            .iter()
            .all(|permission| { value_kind(permission) != Some("preparedSpellPermission") })
    );
}

/// Feature: Tablet's milled card stays playable through the end step and expires in cleanup.
#[test]
fn tablet_permission_survives_until_the_current_turn_cleanup() {
    let mut engine = test_engine(2);
    let mut milled_instant = test_definition("milled-instant", "Instant");
    milled_instant.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "abilityController" },
            "amount": 1
        }]
    })];
    let mut tablet_definition = test_definition("tablet-of-discovery", "Artifact");
    tablet_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "enterBattlefield",
            "object": { "kind": "self" }
        },
        "effects": [{
            "kind": "mill",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "count": 1,
            "bind": "milledCards"
        }, {
            "kind": "grantPermission",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "action": {
                "kind": "play",
                "card": {
                    "kind": "singleBoundObject",
                    "binding": "milledCards"
                },
                "normalTimingApplies": true,
                "normalCostsApply": true
            },
            "duration": { "kind": "untilEndOfCurrentTurn" }
        }]
    })];
    let tablet = test_instance("tablet", tablet_definition, "player-0");
    let trigger_rule = tablet.definition.rules[0].clone();
    engine.state.players[0].battlefield = vec![tablet.clone()];
    engine.state.players[0].library =
        vec![test_instance("milled-card", milled_instant, "player-0")];
    engine.put_triggered_ability_on_stack(&tablet, trigger_rule);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Tablet's trigger resolves");

    let playable_from_graveyard = |engine: &GameEngine| {
        engine.legal_priority_actions(0).iter().any(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("milled-card")
                && action.decisions["castSourceZone"] == "graveyard"
        })
    };
    assert!(playable_from_graveyard(&engine));

    engine.transition_to_step(GameStep::EndStep);
    assert!(playable_from_graveyard(&engine));
    assert_eq!(engine.state.permissions.len(), 1);

    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup expires current-turn permissions");
    assert!(engine.state.permissions.is_empty());
    assert!(!playable_from_graveyard(&engine));
}

#[test]
fn single_cast_permission_prohibits_later_spells_for_the_turn() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    let graveyard_spell = test_instance(
        "graveyard-permanent",
        test_definition("graveyard-permanent", "Creature - Elemental"),
        "player-0",
    );
    let hand_spell = test_instance(
        "hand-permanent",
        test_definition("hand-permanent", "Creature - Elemental"),
        "player-0",
    );
    engine.state.players[0].graveyard = vec![graveyard_spell];
    engine.state.players[0].hand = vec![hand_spell];
    engine.state.permissions.push(json!({
        "kind": "singleCastThenProhibitPermission",
        "action": "cast",
        "cardInstanceId": "graveyard-permanent",
        "expiresAfterTurn": engine.state.turn_number,
        "normalCostsApply": true,
        "normalTimingApplies": true,
        "playerId": "player-0",
        "prohibitAdditionalSpells": true,
    }));

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("graveyard-permanent")
        })
        .expect("the selected graveyard permanent is castable");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("the single permitted spell is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the permitted permanent resolves");

    assert!(engine.spell_casting_prohibited("player-0"));
    assert!(engine.legal_priority_actions(0).iter().all(|action| {
        action.kind != ActionKind::CastSpell
            || action.card_instance_id.as_deref() != Some("hand-permanent")
    }));
}

/// Feature: One attacker exposes players, opposing planeswalkers, and battles as defenders.
#[test]
fn attacker_actions_expose_every_supported_defender_kind() {
    let mut engine = test_engine(3);
    let attacker = test_instance(
        "attacker",
        test_definition("attacker", "Creature - Test"),
        "player-0",
    );
    let mut planeswalker = test_instance(
        "planeswalker",
        test_definition("planeswalker", "Legendary Planeswalker - Test"),
        "player-1",
    );
    planeswalker.counters.insert("loyalty".to_string(), 3);
    let ordinary_land = test_instance(
        "ordinary-land",
        test_definition("ordinary-land", "Land"),
        "player-1",
    );
    let battle = test_instance(
        "battle",
        test_definition("battle", "Battle - Siege"),
        "player-2",
    );
    engine.state.players[0].battlefield = vec![attacker];
    engine.state.players[1].battlefield = vec![planeswalker, ordinary_land];
    engine.state.players[2].battlefield = vec![battle];

    let actions = engine
        .legal_attacker_actions(&BTreeSet::new())
        .into_iter()
        .filter(|action| action.kind == ActionKind::DeclareAttacker)
        .collect::<Vec<_>>();
    let defenders = actions
        .iter()
        .filter_map(|action| action.targets.get("defender"))
        .cloned()
        .collect::<Vec<_>>();

    assert_eq!(actions.len(), 4);
    assert!(defenders.contains(&TargetRef::Player {
        player_id: "player-1".to_string(),
    }));
    assert!(defenders.contains(&TargetRef::Player {
        player_id: "player-2".to_string(),
    }));
    assert!(defenders.contains(&TargetRef::Permanent {
        instance_id: "planeswalker".to_string(),
    }));
    assert!(defenders.contains(&TargetRef::Permanent {
        instance_id: "battle".to_string(),
    }));
    assert!(actions.iter().all(|action| {
        action.label == "Attack with attacker"
            && action.decisions.is_empty()
            && action.targets.len() == 1
    }));
    let player_action = actions
        .iter()
        .find(|action| {
            matches!(
                action.targets.get("defender"),
                Some(TargetRef::Player { player_id }) if player_id == "player-1"
            )
        })
        .expect("player defender action exists");
    let serialized = serde_json::to_value(player_action).expect("attacker action serializes");
    assert_eq!(
        serialized["targets"]["defender"]["player"]["playerId"],
        "player-1"
    );
}

/// Feature: A human can cancel an attacker and redeclare it against another defender.
#[test]
fn human_revises_attacker_target_before_finishing_declarations() {
    #[derive(Default)]
    struct RevisingAttackProvider {
        attacker_stage: usize,
    }

    impl DecisionProvider for RevisingAttackProvider {
        fn choose(
            &mut self,
            state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            match request.kind {
                DecisionKind::Attackers if self.attacker_stage == 0 => {
                    self.attacker_stage = 1;
                    request.options.iter().position(|action| {
                        action.kind == ActionKind::DeclareAttacker
                            && matches!(
                                action.targets.get("defender"),
                                Some(TargetRef::Player { player_id })
                                    if player_id == "player-1"
                            )
                    })
                }
                DecisionKind::Attackers if self.attacker_stage == 1 => {
                    assert!(state.players[0].battlefield[0].tapped);
                    assert!(state.players[0].battlefield[0].flags["attacking"]);
                    self.attacker_stage = 2;
                    request.options.iter().position(|action| {
                        action.kind == ActionKind::CancelAttacker
                            && action.attacker_id.as_deref() == Some("attacker")
                    })
                }
                DecisionKind::Attackers if self.attacker_stage == 2 => {
                    assert!(!state.players[0].battlefield[0].tapped);
                    assert!(
                        !state.players[0].battlefield[0]
                            .flags
                            .get("attacking")
                            .copied()
                            .unwrap_or(false)
                    );
                    self.attacker_stage = 3;
                    request.options.iter().position(|action| {
                        action.kind == ActionKind::DeclareAttacker
                            && matches!(
                                action.targets.get("defender"),
                                Some(TargetRef::Player { player_id })
                                    if player_id == "player-2"
                            )
                    })
                }
                DecisionKind::Attackers => {
                    self.attacker_stage = 4;
                    request
                        .options
                        .iter()
                        .position(|action| action.kind == ActionKind::FinishAttackers)
                }
                DecisionKind::Blockers => request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::FinishBlockers),
                DecisionKind::Priority => request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority),
                _ => Some(0),
            }
            .ok_or_else(|| EngineError::new("expected combat action is unavailable"))
        }

        fn allows_combat_declaration_revisions(&self, player_id: &str) -> bool {
            player_id == "player-0"
        }
    }

    let mut engine = test_engine(3);
    engine.state.players[0].battlefield = vec![test_instance(
        "attacker",
        test_definition("attacker", "Creature - Test"),
        "player-0",
    )];
    let mut provider = RevisingAttackProvider::default();

    engine.run_combat(&mut provider).expect("combat completes");

    assert_eq!(provider.attacker_stage, 4);
    let declarations = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "attackerDeclared")
        .collect::<Vec<_>>();
    assert_eq!(declarations.len(), 1);
    assert_eq!(declarations[0].detail["defendingPlayerId"], "player-2");
}

/// Feature: Multiple blockers can share one attacker and Rust owns their damage division.
#[test]
fn permanent_target_declarations_include_opponent_lands() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = (0..12)
        .map(|index| {
            test_instance(
                &format!("friendly-creature-{index}"),
                test_definition(&format!("friendly-creature-{index}"), "Creature - Test"),
                "player-0",
            )
        })
        .collect();
    let opponent_land = test_instance(
        "opponent-land",
        test_definition("opponent-land", "Land"),
        "player-1",
    );
    engine.state.players[1].battlefield = vec![opponent_land];
    let bounce_spell = CardDefinition {
        rules: vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": [
                    {
                        "id": "targetToReturn",
                        "kind": "chooseTargets",
                        "minimum": 1,
                        "maximum": 1,
                        "candidates": { "kind": "permanents" }
                    },
                    {
                        "id": "targetForDamage",
                        "kind": "chooseTargets",
                        "minimum": 1,
                        "maximum": 1,
                        "candidates": { "kind": "anyTarget" }
                    }
                ]
            },
            "effects": [
                {
                    "kind": "returnToOwnersHand",
                    "object": { "kind": "chosenTarget", "id": "targetToReturn" }
                },
                {
                    "kind": "dealDamage",
                    "source": { "kind": "self" },
                    "amount": { "kind": "integer", "value": 1 },
                    "recipient": { "kind": "chosenTarget", "id": "targetForDamage" }
                }
            ]
        })],
        ..test_definition("bounce-spell", "Instant")
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_card(&bounce_spell, "player-0")
        .expect("the canonical declaration is supported");
    assert!(
        declarations.iter().all(|declaration| {
            declaration.target_order == ["targetToReturn", "targetForDamage"]
        })
    );
    assert!(declarations.iter().any(|declaration| {
        declaration.targets.get("targetToReturn")
            == Some(&TargetRef::Permanent {
                instance_id: "opponent-land".to_string(),
            })
    }));

    engine
        .return_permanent_to_hand("opponent-land")
        .expect("the chosen permanent can be returned");
    assert!(engine.state.players[1].battlefield.is_empty());
    assert!(
        engine.state.players[1]
            .hand
            .iter()
            .any(|card| card.instance_id == "opponent-land")
    );
}

#[test]
fn hexproof_excludes_only_opposing_permanents_from_target_declarations() {
    let mut engine = test_engine(2);
    let mut friendly_definition = test_definition("friendly-hexproof", "Creature - Test");
    friendly_definition.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "hexproof" },
    })];
    let opposing_definition = friendly_definition.clone();
    engine.state.players[0].battlefield = vec![test_instance(
        "friendly-hexproof",
        friendly_definition,
        "player-0",
    )];
    engine.state.players[1].battlefield = vec![test_instance(
        "opposing-hexproof",
        opposing_definition,
        "player-1",
    )];

    let opposing_targets = engine
        .target_candidates("player-0", &json!({ "kind": "permanents" }))
        .expect("permanent target candidates");
    assert!(opposing_targets.contains(&TargetRef::Permanent {
        instance_id: "friendly-hexproof".to_string(),
    }));
    assert!(!opposing_targets.contains(&TargetRef::Permanent {
        instance_id: "opposing-hexproof".to_string(),
    }));

    let owner_targets = engine
        .target_candidates("player-1", &json!({ "kind": "anyTarget" }))
        .expect("any-target candidates");
    assert!(owner_targets.contains(&TargetRef::Permanent {
        instance_id: "opposing-hexproof".to_string(),
    }));
}

/// Feature: Nonland permanent declarations expose every legal object and no lands.
#[test]
fn nonland_permanent_declarations_filter_the_complete_battlefield() {
    let mut engine = test_engine(2);
    let friendly_enchantment = test_instance(
        "friendly-enchantment",
        test_definition("friendly-enchantment", "Enchantment"),
        "player-0",
    );
    let friendly_land = test_instance(
        "friendly-land",
        test_definition("friendly-land", "Land"),
        "player-0",
    );
    let opposing_artifact = test_instance(
        "opposing-artifact",
        test_definition("opposing-artifact", "Artifact"),
        "player-1",
    );
    let opposing_creature = test_instance(
        "opposing-creature",
        test_definition("opposing-creature", "Creature - Test"),
        "player-1",
    );
    let opposing_land = test_instance(
        "opposing-land",
        test_definition("opposing-land", "Land"),
        "player-1",
    );
    engine.state.players[0].battlefield = vec![friendly_enchantment, friendly_land];
    engine.state.players[1].battlefield = vec![opposing_artifact, opposing_creature, opposing_land];
    let spell = CardDefinition {
        rules: vec![json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": [{
                    "id": "targetPermanent",
                    "kind": "chooseTargets",
                    "minimum": 1,
                    "maximum": 1,
                    "candidates": {
                        "kind": "permanents",
                        "where": {
                            "kind": "not",
                            "operand": {
                                "kind": "cardTypeContains",
                                "value": "Land"
                            }
                        }
                    }
                }]
            },
            "effects": []
        })],
        ..test_definition("nonland-target-spell", "Instant")
    };

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let declarations = engine
        .declarations_for_card(&spell, "player-0")
        .expect("the nonland declaration is supported");
    let targets = declarations
        .iter()
        .filter_map(|declaration| declaration.targets.get("targetPermanent"))
        .cloned()
        .collect::<Vec<_>>();

    assert_eq!(targets.len(), 3);
    for instance_id in [
        "friendly-enchantment",
        "opposing-artifact",
        "opposing-creature",
    ] {
        assert!(targets.contains(&TargetRef::Permanent {
            instance_id: instance_id.to_string(),
        }));
    }
    assert!(!targets.contains(&TargetRef::Permanent {
        instance_id: "friendly-land".to_string(),
    }));
    assert!(!targets.contains(&TargetRef::Permanent {
        instance_id: "opposing-land".to_string(),
    }));
}

#[test]
fn conspire_taps_two_matching_creatures_and_copies_the_spell() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut spell = test_definition("conspired-spell", "Sorcery");
    spell.mana_cost = "{R}".to_string();
    spell.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "conspire" },
        }),
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "drawCards",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "count": { "kind": "integer", "value": 1 },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("conspired-spell", spell, "player-0")];
    for instance_id in ["red-a", "red-b"] {
        let mut creature = test_definition(instance_id, "Creature - Goblin");
        creature.mana_cost = "{R}".to_string();
        engine.state.players[0]
            .battlefield
            .push(test_instance(instance_id, creature, "player-0"));
    }
    engine.state.players[0].mana_pool.push(FloatingMana {
        symbol: "R".to_string(),
        spend_restriction: None,
    });
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action
                    .decisions
                    .get("conspireCreatures:0")
                    .and_then(Value::as_array)
                    .is_some_and(|creatures| creatures.len() == 2)
        })
        .expect("paid conspire cast is legal");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("conspired spell is cast");

    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|creature| creature.tapped)
    );
    assert_eq!(engine.state.stack.len(), 2);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("conspire trigger resolves");
    assert_eq!(
        engine
            .state
            .stack
            .iter()
            .filter(|object| object.ability_rule.is_none())
            .count(),
        2
    );
    assert!(
        engine
            .state
            .stack
            .iter()
            .any(|object| is_spell_copy(&object.card))
    );
}

#[test]
fn replicate_pays_each_additional_cost_and_copies_the_spell() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut spell = test_definition("train-of-thought", "Sorcery");
    spell.mana_cost = "{U}".to_string();
    spell.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "replicate",
                "cost": { "kind": "payMana", "manaCost": "{1}{U}" },
                "repeatable": true,
            },
        }),
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "drawCards",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "count": { "kind": "integer", "value": 1 },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("train-of-thought", spell, "player-0")];
    engine.state.players[0].library = vec![
        test_instance(
            "draw-one",
            test_definition("draw-one", "Artifact"),
            "player-0",
        ),
        test_instance(
            "draw-two",
            test_definition("draw-two", "Artifact"),
            "player-0",
        ),
    ];
    engine.state.players[0].mana_pool = vec![
        FloatingMana {
            symbol: "U".to_string(),
            spend_restriction: None,
        },
        FloatingMana {
            symbol: "U".to_string(),
            spend_restriction: None,
        },
        FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        },
    ];
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action
                    .decisions
                    .get("replicateCount:0")
                    .and_then(Value::as_u64)
                    == Some(1)
        })
        .expect("one replicate payment is legal");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("replicated spell is cast");
    assert_eq!(engine.state.stack.len(), 2);
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| { event.kind == "replicateTriggered" && event.detail["copyCount"] == 1 })
    );

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("replicate trigger resolves");
    assert_eq!(
        engine
            .state
            .stack
            .iter()
            .filter(|object| object.ability_rule.is_none())
            .count(),
        2
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("spell copy resolves");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("original spell resolves");

    assert_eq!(engine.state.players[0].hand.len(), 2);
    assert_eq!(engine.state.players[0].graveyard.len(), 1);
    assert!(engine.state.stack.is_empty());
}

#[test]
fn threefold_signal_replicates_three_color_permanents_as_tokens() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut signal = test_definition("threefold-signal", "Artifact");
    signal.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "grantReplicate",
            "spells": {
                "kind": "spells",
                "controller": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "where": {
                    "kind": "compare",
                    "operator": "==",
                    "left": {
                        "kind": "colorCountOf",
                        "object": { "kind": "candidate" },
                    },
                    "right": { "kind": "integer", "value": 3 },
                },
            },
            "cost": { "kind": "payMana", "manaCost": "{3}" },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("threefold-signal", signal, "player-0")];
    let mut three_color = test_definition("three-color-creature", "Creature - Test");
    three_color.mana_cost = "{W}{U}{B}".to_string();
    let mut two_color = test_definition("two-color-creature", "Creature - Test");
    two_color.mana_cost = "{W}{U}".to_string();
    engine.state.players[0].hand = vec![
        test_instance("three-color-creature", three_color, "player-0"),
        test_instance("two-color-creature", two_color, "player-0"),
    ];
    engine.state.players[0].mana_pool = ["W", "U", "B", "C", "C", "C"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    let actions = engine.legal_priority_actions(0);
    assert!(
        actions
            .iter()
            .filter(|action| { action.card_instance_id.as_deref() == Some("two-color-creature") })
            .all(|action| !action.decisions.contains_key("replicateCount:0"))
    );
    let action = actions
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("three-color-creature")
                && action
                    .decisions
                    .get("replicateCount:0")
                    .and_then(Value::as_u64)
                    == Some(1)
        })
        .expect("Threefold Signal grants one affordable replicate payment");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("three-color permanent is cast with replicate");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("replicate trigger resolves");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("permanent copy resolves");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("original permanent resolves");

    let creatures = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.id == "three-color-creature")
        .collect::<Vec<_>>();
    assert_eq!(creatures.len(), 2);
    assert_eq!(
        creatures
            .iter()
            .filter(|card| card.definition.is_token)
            .count(),
        1
    );
    assert!(
        creatures
            .iter()
            .all(|card| !card.flags.get("isSpellCopy").copied().unwrap_or(false))
    );
}

#[test]
fn copied_x_permanent_propagates_x_to_its_enter_trigger() {
    let mut engine = test_engine(2);
    let mut x_creature = test_definition("x-librarian", "Creature - Spirit");
    x_creature.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [
            {
                "kind": "putCounters",
                "permanent": { "kind": "self" },
                "counter": "+1/+1",
                "count": { "kind": "sourceCastXValue" },
            },
            {
                "kind": "drawCards",
                "player": { "kind": "abilityController" },
                "count": {
                    "kind": "divide",
                    "left": { "kind": "sourceCastXValue" },
                    "right": { "kind": "integer", "value": 2 },
                    "round": "down",
                },
            },
        ],
    })];
    let card = test_instance("x-librarian", x_creature, "player-0");
    engine.state.stack.push(StackObject {
        id: "stack:original".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::from([("xValue".to_string(), Value::from(5))]),
        targets: BTreeMap::new(),
    });
    engine.state.players[0].library = (0..3)
        .map(|index| {
            test_instance(
                &format!("draw-{index}"),
                test_definition(&format!("draw-{index}"), "Artifact"),
                "player-0",
            )
        })
        .collect();
    let initial_hand_size = engine.state.players[0].hand.len();

    engine
        .copy_stack_object("stack:original")
        .expect("the X permanent spell is copied");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the copied permanent becomes a token");
    assert_eq!(
        engine.state.stack.last().expect("enter trigger").decisions["xValue"],
        5
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the copied permanent's enter trigger resolves");

    let token = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.definition.id == "x-librarian")
        .expect("the copied permanent is on the battlefield");
    assert!(token.definition.is_token);
    assert_eq!(token.counters.get("+1/+1"), Some(&5));
    assert_eq!(engine.state.players[0].hand.len(), initial_hand_size + 2);
}

#[test]
fn room_cast_unlocks_one_door_then_offers_the_other_at_sorcery_speed() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut room = test_definition("test-room", "Enchantment - Room // Enchantment - Room");
    room.mana_cost = "{0} // {0}".to_string();
    room.rules = vec![
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "roomDoorIndex": 0,
            "event": {
                "kind": "doorUnlocked",
                "object": { "kind": "self" },
            },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        }),
        json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "roomDoorIndex": 1,
            "event": {
                "kind": "doorUnlocked",
                "object": { "kind": "self" },
            },
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "amount": { "kind": "integer", "value": 1 },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("test-room", room, "player-0")];
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get("roomDoor").and_then(Value::as_u64) == Some(0)
        })
        .expect("first room door can be cast");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("room cast succeeds");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("room permanent resolves");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("first door trigger resolves");

    let unlock = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action
                .decisions
                .get("roomUnlockDoor")
                .and_then(Value::as_u64)
                == Some(1)
        })
        .expect("locked second door can be unlocked");
    engine
        .apply_priority_action(&unlock, &mut EmeritusDecisionProvider)
        .expect("second door unlock succeeds");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("second door trigger resolves");

    let room = &engine.state.players[0].battlefield[0];
    assert_eq!(engine.state.players[0].life, 22);
    assert_eq!(room.flags.get("roomDoor0Unlocked"), Some(&true));
    assert_eq!(room.flags.get("roomDoor1Unlocked"), Some(&true));
}

#[test]
fn waterbend_taps_artifacts_and_creatures_to_pay_its_additional_cost() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut spell = test_definition("waterbend-spell", "Sorcery");
    spell.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "waterbend",
                "cost": { "kind": "payMana", "manaCost": "{2}" },
                "optional": false,
            },
        }),
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "drawCards",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" },
                },
                "count": { "kind": "integer", "value": 1 },
            }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("waterbend-spell", spell, "player-0")];
    engine.state.players[0].battlefield = vec![
        test_instance(
            "waterbend-artifact",
            test_definition("waterbend-artifact", "Artifact"),
            "player-0",
        ),
        test_instance(
            "waterbend-creature",
            test_definition("waterbend-creature", "Creature - Ally"),
            "player-0",
        ),
    ];

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.kind == ActionKind::CastSpell)
        .expect("waterbend spell is payable without lands");
    assert_eq!(action.payment_sources.len(), 2);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("waterbend spell casts");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
}

#[test]
fn earthbent_land_returns_tapped_after_it_is_exiled() {
    let mut engine = test_engine(2);
    let land = test_instance(
        "earthbend-land",
        test_definition("earthbend-land", "Land"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![land];
    let source = StackObject {
        id: "stack:earthbend".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "earthbend-source",
            test_definition("earthbend-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "earthbendLand0".to_string(),
            TargetRef::Permanent {
                instance_id: "earthbend-land".to_string(),
            },
        )]),
    };
    let earthbend_rule = no_lands_rules(
        "Earthbend Source",
        "Sorcery",
        Some("{2}{G}"),
        "Earthbend 3.",
    )
    .into_iter()
    .next()
    .expect("Earthbend 3 compiles to one spell ability");
    execute_effects_at_resolution_start(
        &mut engine,
        &earthbend_rule["effects"],
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("earthbend resolves");
    engine
        .exile_permanent("earthbend-land")
        .expect("earthbent land is exiled");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the earthbend return trigger resolves");
    }

    let returned = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "earthbend-land")
        .expect("earthbent land returned");
    assert!(returned.tapped);
    assert_eq!(returned.definition.type_line, "Land");
    assert!(engine.state.players[0].exile.is_empty());
}

#[test]
fn earthbend_can_target_a_nontoken_artifact_made_a_land_by_toph() {
    let mut engine = test_engine(2);
    let mut toph = test_definition("toph-metalbender", "Legendary Creature - Human Warrior");
    toph.name = "Toph, the First Metalbender".to_string();
    toph.rules = no_lands_rules(
        "Toph, the First Metalbender",
        "Legendary Creature - Human Warrior Ally",
        Some("{1}{R}{G}{W}"),
        "Nontoken artifacts you control are lands in addition to their other types. (They don't gain the ability to {T} for mana.)",
    );
    let earthbend_rule = no_lands_rules(
        "Earthbend Source",
        "Sorcery",
        Some("{2}{G}"),
        "Earthbend 3.",
    )
    .into_iter()
    .next()
    .expect("Earthbend 3 compiles to one spell ability");
    engine.state.players[0].battlefield = vec![
        test_instance("toph-metalbender", toph, "player-0"),
        test_instance(
            "stone-of-erech",
            test_definition("stone-of-erech", "Legendary Artifact"),
            "player-0",
        ),
    ];
    let candidates = earthbend_rule["declaration"]["decisions"][0]["candidates"].clone();

    let targets = engine
        .target_candidates("player-0", &candidates)
        .expect("earthbend target candidates are supported");

    assert!(targets.contains(&TargetRef::Permanent {
        instance_id: "stone-of-erech".to_string(),
    }));

    let source = StackObject {
        id: "stack:earthbend-artifact".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "earthbend-source",
            test_definition("earthbend-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "earthbendLand0".to_string(),
            TargetRef::Permanent {
                instance_id: "stone-of-erech".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &earthbend_rule["effects"],
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("earthbend resolves on the artifact land");

    let stone = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "stone-of-erech")
        .expect("Stone of Erech remains on the battlefield");
    assert!(stone.definition.type_line.contains("Creature"));
    assert_eq!(stone.counters.get("+1/+1"), Some(&3));
}

#[test]
fn priority_fingerprint_ignores_event_history_but_tracks_game_changes() {
    let mut engine = test_engine(2);
    let initial = engine.priority_state_fingerprint();
    engine.record_event("testOnly", None, None, json!({}));
    engine.state.priority_player = Some(1);
    assert_eq!(engine.priority_state_fingerprint(), initial);

    engine.state.players[0].life -= 1;
    assert_ne!(engine.priority_state_fingerprint(), initial);
}

#[test]
fn generic_affinity_and_conditional_power_bonus_execute_from_canonical_rules() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;

    let mut affinity_source = test_definition("affinity-source", "Enchantment");
    affinity_source.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "reduceCastingCost",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": null,
            "amount": {
                "kind": "countPermanents",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
            "duringOtherPlayersTurns": false,
        }],
    })];
    engine.state.players[0].battlefield = vec![
        test_instance("affinity-source", affinity_source, "player-0"),
        test_instance(
            "affinity-creature-a",
            test_definition("affinity-creature-a", "Creature"),
            "player-0",
        ),
        test_instance(
            "affinity-creature-b",
            test_definition("affinity-creature-b", "Creature"),
            "player-0",
        ),
    ];
    let mut reduced_spell = test_definition("reduced-spell", "Creature");
    reduced_spell.mana_cost = "{3}".to_string();
    engine.state.players[0].hand = vec![test_instance("reduced-spell", reduced_spell, "player-0")];
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "C".to_string(),
        spend_restriction: None,
    }];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(engine.legal_priority_actions(0).iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some("reduced-spell")
    }));

    let mut infusion = test_definition("conditional-bonus", "Creature");
    infusion.power = Some("1".to_string());
    infusion.toughness = Some("1".to_string());
    infusion.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "condition": {
            "kind": "compare",
            "operator": ">",
            "left": {
                "kind": "lifeGainedThisTurn",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
            "right": { "kind": "integer", "value": 0 },
        },
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": { "kind": "self" },
            "power": { "kind": "integer", "value": 2 },
            "toughness": { "kind": "integer", "value": 0 },
        }],
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "conditional-bonus",
        infusion,
        "player-0",
    ));
    let infusion_index = engine.state.players[0].battlefield.len() - 1;
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[infusion_index]),
        1
    );
    engine
        .gain_life("player-0", 1, None)
        .expect("life gain records the condition event");
    assert_eq!(
        engine.current_power(&engine.state.players[0].battlefield[infusion_index]),
        3
    );
}

#[test]
fn eye_of_ugin_reduces_only_colorless_eldrazi_spells() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;

    let mut eye = test_definition("eye-of-ugin", "Legendary Land");
    eye.name = "Eye of Ugin".to_string();
    // The real Oracle reduction compiles to a candidate color-count
    // comparison, which the checked casting-cost query must accept.
    eye.rules = no_lands_rules(
        "Eye of Ugin",
        "Legendary Land",
        None,
        "Colorless Eldrazi spells you cast cost {2} less to cast.",
    );
    engine.state.players[0].battlefield = vec![test_instance("eye", eye, "player-0")];

    let mut eldrazi = test_definition("eye-target", "Creature - Eldrazi");
    eldrazi.mana_cost = "{3}".to_string();
    let mut ordinary = test_definition("ordinary-target", "Artifact Creature - Golem");
    ordinary.mana_cost = "{3}".to_string();
    engine.state.players[0].hand = vec![
        test_instance("eye-target", eldrazi, "player-0"),
        test_instance("ordinary-target", ordinary, "player-0"),
    ];
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "C".to_string(),
        spend_restriction: None,
    }];

    let actions = engine.legal_priority_actions(0);
    assert!(actions.iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some("eye-target")
    }));
    assert!(actions.iter().all(|action| {
        action.kind != ActionKind::CastSpell
            || action.card_instance_id.as_deref() != Some("ordinary-target")
    }));
}

#[test]
fn storm_counts_prior_casts_and_permanent_copies_become_tokens() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut aeve = test_definition("aeve", "Legendary Creature - Ooze");
    aeve.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "storm" },
        }),
        json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{ "kind": "removeLegendaryFromTokenCopy" }],
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("aeve", aeve, "player-0")];
    for index in 0..2 {
        engine.record_event(
            "spellCast",
            Some("player-0".to_string()),
            Some(format!("prior-{index}")),
            json!({ "stackId": format!("prior-stack-{index}") }),
        );
    }
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("aeve")
        })
        .expect("Aeve is castable");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("Aeve is cast");
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| { event.kind == "stormTriggered" && event.detail["copyCount"] == 2 })
    );
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("storm trigger resolves");
    assert_eq!(
        engine
            .state
            .stack
            .iter()
            .filter(|object| object.ability_rule.is_none())
            .count(),
        3
    );
    for _ in 0..3 {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("Aeve or a storm copy resolves");
    }
    assert_eq!(engine.state.players[0].battlefield.len(), 3);
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.is_token)
            .count(),
        2
    );
}

#[test]
fn plotted_card_waits_until_a_future_turn_and_casts_for_free() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut plotted = test_definition("plotted", "Creature - Scout");
    plotted.mana_cost = "{5}{G}".to_string();
    plotted.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "plot",
            "cost": { "kind": "payMana", "manaCost": "{0}" },
        },
    })];
    engine.state.players[0].hand = vec![test_instance("plotted", plotted, "player-0")];
    let plot = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.decisions["plot"] == true)
        .expect("plot action is legal");

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&plot, &mut EmeritusDecisionProvider)
        .expect("plot special action succeeds");
    assert_eq!(engine.state.players[0].exile.len(), 1);
    assert!(!engine.legal_priority_actions(0).iter().any(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some("plotted")
    }));

    engine.state.turn_number += 1;
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("plotted")
                && action.decisions["castPlottedCard"] == true
                && action.decisions["withoutPayingManaCost"] == true
        })
        .expect("plotted card is free on a later turn");
    engine
        .apply_priority_action(&cast, &mut EmeritusDecisionProvider)
        .expect("plotted card is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("plotted creature resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "plotted")
    );
}

#[test]
fn taigam_copies_then_suspends_the_original_spell_with_four_counters() {
    let mut engine = test_engine(2);
    let original_card = test_instance(
        "second-spell",
        test_definition("second-spell", "Sorcery"),
        "player-0",
    );
    engine.state.stack.push(StackObject {
        id: "stack:original".to_string(),
        controller: "player-0".to_string(),
        card: original_card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine.state.stack.push(StackObject {
        id: "stack:taigam-trigger".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "taigam",
            test_definition("taigam", "Legendary Creature - Human Monk"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "effects": [
                {
                    "kind": "copyStackItem",
                    "object": { "kind": "triggeringStackObject" },
                    "controller": { "kind": "abilityController" },
                },
                {
                    "kind": "suspendStackItem",
                    "object": { "kind": "triggeringStackObject" },
                    "timeCounters": { "kind": "integer", "value": 4 },
                },
            ],
        })),
        decisions: BTreeMap::from([(
            "triggeringStackId".to_string(),
            Value::String("stack:original".to_string()),
        )]),
        targets: BTreeMap::new(),
    });

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Taigam trigger resolves");

    assert_eq!(engine.state.stack.len(), 1);
    assert!(
        engine.state.stack[0]
            .card
            .flags
            .get("isSpellCopy")
            .copied()
            .unwrap_or(false)
    );
    let suspended = engine.state.players[0]
        .exile
        .iter()
        .find(|card| card.instance_id == "second-spell")
        .expect("original spell is exiled");
    assert!(suspended.flags.get("suspended").copied().unwrap_or(false));
    assert_eq!(suspended.counters.get("time"), Some(&4));
}

#[test]
fn suspend_removes_time_counters_and_casts_the_card_for_free() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut suspended = test_definition("rift-sower", "Creature - Elf Druid");
    suspended.mana_cost = "{2}{G}".to_string();
    suspended.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "suspend",
            "timeCounters": 1,
            "cost": { "kind": "payMana", "manaCost": "{0}" },
        },
    })];
    engine.state.players[0].hand = vec![test_instance("rift-sower", suspended, "player-0")];
    let suspend = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.decisions["suspend"] == true)
        .expect("suspend action is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&suspend, &mut EmeritusDecisionProvider)
        .expect("card is suspended");
    assert_eq!(engine.state.players[0].exile[0].counters["time"], 1);

    engine.enqueue_step_triggers("upkeep");
    assert_eq!(
        engine.state.stack.len(),
        1,
        "the exile-zone upkeep trigger of the suspended card"
    );
    engine
        .resolve_top_stack(&mut CastSpellDecisionProvider)
        .expect("the upkeep trigger removes the last time counter");
    assert_eq!(engine.state.players[0].exile[0].counters["time"], 0);
    // CR 702.62a: removing the last counter is a separate triggered ability.
    assert!(engine.state.stack.iter().any(|object| {
        object.card.instance_id == "rift-sower"
            && object.ability_kind.as_deref() == Some("triggeredAbility")
    }));
    engine
        .resolve_top_stack(&mut CastSpellDecisionProvider)
        .expect("the last-counter trigger casts the card without paying");
    assert!(engine.state.stack.iter().any(|object| {
        object.card.instance_id == "rift-sower" && object.ability_rule.is_none()
    }));
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("suspended creature resolves");
    let permanent = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "rift-sower")
        .expect("suspended creature entered");
    assert!(engine.permanent_has_keyword(permanent, "haste"));
}

#[test]
fn imoti_grants_cascade_to_six_mana_spells() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    let mut imoti = test_definition("imoti", "Legendary Creature - Naga Druid");
    imoti.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "grantCascadeToSpells",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "minimumManaValue": 6,
        }],
    })];
    engine.state.players[0].battlefield = vec![test_instance("imoti", imoti, "player-0")];
    let mut large_spell = test_definition("large-spell", "Creature - Beast");
    large_spell.mana_cost = "{6}".to_string();
    engine.state.players[0].hand = vec![test_instance("large-spell", large_spell, "player-0")];
    engine.state.players[0].mana_pool = ["C", "C", "C", "C", "C", "C"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("large-spell"))
        .expect("six-mana spell is castable");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("six-mana spell is cast");

    assert!(engine.state.events.iter().any(|event| {
        event.kind == "cascadeTriggered" && event.card_instance_id.as_deref() == Some("large-spell")
    }));
}

#[test]
fn convoke_uses_summoning_sick_creatures_for_colored_and_generic_mana() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let mut spell = test_definition("convoke-spell", "Creature - Human Cleric");
    spell.mana_cost = "{1}{W}".to_string();
    spell.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "convoke" },
    }));
    engine.state.players[0].hand = vec![test_instance("convoke-spell", spell, "player-0")];

    let mut white_creature = test_definition("white-creature", "Creature - Citizen");
    white_creature.mana_cost = "{W}".to_string();
    let mut white_creature = test_instance("white-creature", white_creature, "player-0");
    white_creature.summoning_sick = true;
    let mut colorless_creature = test_instance(
        "colorless-creature",
        test_definition("colorless-creature", "Artifact Creature - Golem"),
        "player-0",
    );
    colorless_creature.summoning_sick = true;
    engine.state.players[0].battlefield = vec![white_creature, colorless_creature];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("convoke-spell")
                && action.decisions["convokeCount"] == 2
        })
        .expect("two creatures can fully convoke the spell");
    assert_eq!(
        action.decisions["convokeSources"]
            .as_array()
            .expect("convoke sources")
            .len(),
        2
    );

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("convoke spell is cast");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| permanent.tapped)
    );
}

#[test]
fn teamwork_uses_any_creature_combination_meeting_the_power_threshold() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;

    let mut spell = test_definition("teamwork-spell", "Sorcery");
    spell.mana_cost = "{0}".to_string();
    spell.rules = vec![
        json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": [],
        }),
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "teamwork", "minimumPower": 2 },
        }),
    ];
    engine.state.players[0].hand = vec![test_instance("teamwork-spell", spell, "player-0")];

    let mut scout = test_definition("team-scout", "Creature - Scout");
    scout.power = Some("1".to_string());
    scout.toughness = Some("1".to_string());
    let mut hero = test_definition("team-hero", "Creature - Hero");
    hero.power = Some("2".to_string());
    hero.toughness = Some("2".to_string());
    engine.state.players[0].battlefield = vec![
        test_instance("team-scout", scout, "player-0"),
        test_instance("team-hero", hero, "player-0"),
    ];

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("teamwork-spell")
                && action.decisions["teamworkCreatures:1"] == json!(["team-hero"])
        })
        .expect("the two-power creature can pay teamwork 2 by itself");
    assert!(action.payment_sources.is_empty());

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("teamwork spell is cast");

    assert!(!engine.state.players[0].battlefield[0].tapped);
    assert!(engine.state.players[0].battlefield[1].tapped);
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "permanentTapped" && event.card_instance_id.as_deref() == Some("team-hero")
    }));
}

#[test]
fn predator_ooze_triggers_only_for_a_creature_it_damaged_this_turn() {
    let mut engine = test_engine(2);
    let mut predator = test_definition("predator", "Creature - Ooze");
    predator.rules.push(json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "permanentDied",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "damagedBySourceThisTurn": true,
        },
        "effects": [{
            "kind": "putCounters",
            "permanent": { "kind": "abilitySource" },
            "counter": "+1/+1",
            "count": { "kind": "integer", "value": 1 },
        }],
    }));
    engine.state.players[0].battlefield = vec![test_instance("predator", predator, "player-0")];
    engine.state.players[1].battlefield = vec![test_instance(
        "victim",
        test_definition("victim", "Creature - Bear"),
        "player-1",
    )];

    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "victim".to_string(),
            },
            1,
            "predator",
        )
        .expect("Predator damages the victim");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("victim", "destroyed")
        .expect("victim dies later this turn");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Predator trigger resolves");

    assert_eq!(
        engine.state.players[0].battlefield[0].counters.get("+1/+1"),
        Some(&1)
    );
}

#[test]
fn metamorphic_alteration_copies_the_choice_until_the_aura_leaves() {
    let mut engine = test_engine(2);
    let mut chosen_definition = test_definition("chosen", "Creature - Dragon");
    chosen_definition.name = "Chosen Dragon".to_string();
    chosen_definition.power = Some("6".to_string());
    chosen_definition.toughness = Some("5".to_string());
    let chosen = test_instance("chosen", chosen_definition, "player-0");

    let original_definition = test_definition("enchanted", "Creature - Bear");
    let enchanted = test_instance("enchanted", original_definition.clone(), "player-0");

    let mut aura_definition = test_definition("alteration", "Enchantment - Aura");
    aura_definition.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "enchant",
                "target": { "kind": "cardTypeContains", "value": "Creature" },
            },
        }),
        json!({
            "kind": "storedDecisionValue",
            "decisionId": "chosenCreature",
            "value": "chosen",
        }),
        json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{
                "kind": "copyAttachedFromStoredCreature",
                "attachment": { "kind": "self" },
                "decisionId": "chosenCreature",
            }],
        }),
    ];
    let mut aura = test_instance("alteration", aura_definition, "player-0");
    aura.attached_to = Some("enchanted".to_string());
    engine.state.players[0].battlefield = vec![chosen, enchanted, aura];

    engine.apply_stored_copy_aura("alteration");
    let copied = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "enchanted")
        .expect("enchanted creature remains");
    assert_eq!(copied.definition.name, "Chosen Dragon");
    assert_eq!(engine.current_power(copied), 6);

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .move_permanent_to_graveyard("alteration", "destroyed")
        .expect("Aura leaves");
    let restored = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "enchanted")
        .expect("enchanted creature remains after Aura leaves");
    assert_eq!(restored.definition, original_definition);
}

#[test]
fn prototype_uses_alternate_characteristics_until_the_permanent_leaves() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].hand.clear();
    engine.state.players[0].mana_pool = ["C", "C", "C", "C", "U", "U"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    let mut definition = test_definition("depth-charge", "Artifact Creature - Dreadnought");
    definition.name = "Depth Charge Colossus".to_string();
    definition.mana_cost = "{9}".to_string();
    definition.power = Some("9".to_string());
    definition.toughness = Some("9".to_string());
    definition.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "prototype",
            "cost": { "kind": "payMana", "manaCost": "{4}{U}{U}" },
            "power": { "kind": "integer", "value": 6 },
            "toughness": { "kind": "integer", "value": 6 },
        },
    })];
    engine.state.players[0].hand = vec![test_instance("depth-charge", definition, "player-0")];

    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.decisions["usePrototype"] == true)
        .expect("prototype cast is available");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("prototype is cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("prototype resolves");

    let permanent = &engine.state.players[0].battlefield[0];
    assert_eq!(engine.current_power(permanent), 6);
    assert_eq!(engine.current_toughness(permanent), 6);
    engine
        .move_permanent_to_graveyard("depth-charge", "destroyed")
        .expect("prototype leaves the battlefield");
    assert_eq!(
        engine.state.players[0].graveyard[0]
            .definition
            .power
            .as_deref(),
        Some("9")
    );
    assert_eq!(
        engine.state.players[0].graveyard[0].flags.get("prototyped"),
        None
    );
}

#[test]
fn odric_makes_the_attacking_player_choose_defending_creatures_blocks() {
    #[derive(Default)]
    struct OdricBlocksProvider {
        attacker_declared: bool,
        attacker_chose_blocks: bool,
    }

    impl DecisionProvider for OdricBlocksProvider {
        fn choose(
            &mut self,
            _state: &GameState,
            request: &EngineDecisionRequest,
        ) -> Result<usize, EngineError> {
            match request.kind {
                DecisionKind::Attackers if !self.attacker_declared => {
                    self.attacker_declared = true;
                    request
                        .options
                        .iter()
                        .position(|action| {
                            action.kind == ActionKind::DeclareAttacker
                                && action.attacker_id.as_deref() == Some("attacker")
                        })
                        .ok_or_else(|| EngineError::new("attacker is unavailable"))
                }
                DecisionKind::Attackers => request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::FinishAttackers)
                    .ok_or_else(|| EngineError::new("finish attackers is unavailable")),
                DecisionKind::Blockers => {
                    self.attacker_chose_blocks = request.player_id == "player-0";
                    request
                        .options
                        .iter()
                        .position(|action| action.kind == ActionKind::FinishBlockers)
                        .ok_or_else(|| EngineError::new("finish blockers is unavailable"))
                }
                DecisionKind::Priority => request
                    .options
                    .iter()
                    .position(|action| action.kind == ActionKind::PassPriority)
                    .ok_or_else(|| EngineError::new("pass priority is unavailable")),
                _ => Ok(0),
            }
        }

        fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
            true
        }
    }

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance(
        "attacker",
        test_definition("attacker", "Creature - Soldier"),
        "player-0",
    )];
    engine.state.players[1].battlefield = vec![test_instance(
        "blocker",
        test_definition("blocker", "Creature - Soldier"),
        "player-1",
    )];
    engine.state.rule_modifiers.push(json!({
        "kind": "odricChoosesBlocks",
        "playerId": "player-0",
        "expiresAfterTurn": engine.state.turn_number,
    }));
    let mut provider = OdricBlocksProvider::default();

    engine.run_combat(&mut provider).expect("combat completes");
    assert!(provider.attacker_chose_blocks);
}

#[test]
fn fixed_mana_spell_adds_every_symbol_from_its_canonical_effect() {
    let mut engine = test_engine(2);
    engine.state.players[0].mana_pool.clear();
    let mut definition = test_definition("seething-song", "Instant");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "addMana",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" },
            },
            "mana": "{R}{R}{R}{R}{R}",
        }],
    })];
    engine.state.stack.push(StackObject {
        id: "stack:seething-song".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("seething-song", definition, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Seething Song resolves");

    assert_eq!(engine.state.players[0].mana_pool.len(), 5);
    assert!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .all(|mana| mana.symbol == "R")
    );
}

#[test]
fn hone_counters_on_any_equipment_increase_the_equipped_creatures_power() {
    let mut engine = test_engine(2);
    let creature = test_instance(
        "equipped-creature",
        test_definition("equipped-creature", "Creature - Test"),
        "player-0",
    );
    let mut equipment = test_instance(
        "test-equipment",
        test_definition("test-equipment", "Artifact - Equipment"),
        "player-0",
    );
    equipment.attached_to = Some(creature.instance_id.clone());
    equipment.counters.insert("hone".to_string(), 3);
    engine.state.players[0].battlefield = vec![creature.clone(), equipment];

    assert_eq!(engine.current_power(&creature), 5);
    assert_eq!(engine.current_toughness(&creature), 2);
}

#[test]
fn storied_grants_an_enduring_story_once_the_generic_threshold_is_met() {
    let mut engine = test_engine(2);
    let mut storied = test_definition("storied-source", "Legendary Creature - Test");
    storied.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "storied" },
    })];
    engine.state.players[0].battlefield = vec![
        test_instance("storied-source", storied, "player-0"),
        test_instance(
            "qualifying-artifact",
            test_definition("qualifying-artifact", "Artifact"),
            "player-0",
        ),
        test_instance(
            "qualifying-saga",
            test_definition("qualifying-saga", "Enchantment - Saga"),
            "player-0",
        ),
    ];

    engine.check_state_based_actions();
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("enduringStory") && modifier["playerId"] == "player-0"
    }));

    engine.state.players[0].battlefield.clear();
    engine.check_state_based_actions();
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("enduringStory") && modifier["playerId"] == "player-0"
    }));
}

#[test]
fn enduring_story_attack_tax_only_applies_after_the_story_is_gained() {
    let mut engine = test_engine(2);
    let mut tax_definition = test_definition("story-tax", "Legendary Creature - Dwarf");
    tax_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "attackTax",
            "protectedPlayer": { "kind": "abilityController" },
            "amount": { "kind": "integer", "value": 1 },
            "condition": {
                "kind": "hasEnduringStory",
                "player": { "kind": "abilityController" },
            },
        }],
    })];
    engine.state.players[0].battlefield =
        vec![test_instance("story-tax", tax_definition, "player-0")];
    let mut attacker = test_instance(
        "attacker",
        test_definition("attacker", "Creature - Soldier"),
        "player-1",
    );
    attacker.summoning_sick = false;
    engine.state.players[1].battlefield = vec![attacker];
    engine.state.active_player = 1;

    let attacks_player_zero = |actions: &[LegalAction]| {
        actions.iter().any(|action| {
            action.attacker_id.as_deref() == Some("attacker")
                && matches!(
                    action.targets.get("defender"),
                    Some(TargetRef::Player { player_id }) if player_id == "player-0"
                )
        })
    };
    assert!(attacks_player_zero(
        &engine.legal_attacker_actions(&BTreeSet::new())
    ));

    engine.state.rule_modifiers.push(json!({
        "kind": "enduringStory",
        "playerId": "player-0",
    }));
    assert!(!attacks_player_zero(
        &engine.legal_attacker_actions(&BTreeSet::new())
    ));

    engine.state.players[1].mana_pool.push(FloatingMana {
        symbol: "C".to_string(),
        spend_restriction: None,
    });
    assert!(attacks_player_zero(
        &engine.legal_attacker_actions(&BTreeSet::new())
    ));
}

#[test]
fn draw_threshold_combat_trigger_buffs_only_another_controlled_creature() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Toymaker".to_string(),
        type_line: "Creature - Dwarf Citizen".to_string(),
        mana_cost: Some("{2}{W}".to_string()),
        oracle_text: Some(
            "At the beginning of combat on your turn, if you've drawn two or more cards this turn, another target creature you control gets +3/+0 and gains first strike until end of turn."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("draw-threshold combat trigger parses canonically");
    assert!(rule_is_executable(&rule));

    let mut source_definition = test_definition("test-toymaker", "Creature - Dwarf Citizen");
    source_definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.players[0].battlefield = vec![
        test_instance("test-toymaker", source_definition, "player-0"),
        test_instance(
            "another-creature",
            test_definition("another-creature", "Creature - Soldier"),
            "player-0",
        ),
    ];

    engine.enqueue_step_triggers("beginCombat");
    assert!(engine.state.stack.is_empty());
    for _ in 0..2 {
        engine.record_event("cardDrawn", Some("player-0".to_string()), None, json!({}));
    }
    engine.enqueue_step_triggers("beginCombat");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("resolve the draw-threshold combat trigger");

    let source = &engine.state.players[0].battlefield[0];
    let target = &engine.state.players[0].battlefield[1];
    assert_eq!(engine.current_power(source), 2);
    assert_eq!(engine.current_power(target), 5);
    assert!(engine.permanent_has_keyword(target, "firstStrike"));
}

#[test]
fn target_qualified_reduction_is_applied_after_spell_targets_are_declared() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Magnificent End".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{3}{W}".to_string()),
        oracle_text: Some(
            "This spell costs {3} less to cast if it targets a tapped creature.\nTest Magnificent End deals 5 damage to target creature."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| {
            ability
                .rule
                .clone()
                .unwrap_or_else(|| panic!("unsupported ability: {}", ability.source.text))
        })
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable));

    let mut spell_definition = test_definition("test-magnificent-end", "Instant");
    spell_definition.name = "Test Magnificent End".to_string();
    spell_definition.mana_cost = "{3}{W}".to_string();
    spell_definition.rules = rules;
    let mut tapped = test_instance(
        "tapped-target",
        test_definition("tapped-target", "Creature - Giant"),
        "player-1",
    );
    tapped.tapped = true;
    let untapped = test_instance(
        "untapped-target",
        test_definition("untapped-target", "Creature - Giant"),
        "player-1",
    );
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].hand = vec![test_instance(
        "test-magnificent-end",
        spell_definition,
        "player-0",
    )];
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "W".to_string(),
        spend_restriction: None,
    }];
    engine.state.players[1].battlefield = vec![tapped, untapped];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("test-magnificent-end")
        })
        .collect::<Vec<_>>();
    assert!(!actions.is_empty());
    assert!(actions.iter().all(|action| {
        action.targets.get("targetPermanent")
            == Some(&TargetRef::Permanent {
                instance_id: "tapped-target".to_string(),
            })
    }));
    engine
        .apply_priority_action(&actions[0], &mut EmeritusDecisionProvider)
        .expect("cast using the target-qualified reduction");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("resolve the reduced spell");
    assert!(engine.permanent_position("tapped-target").is_none());
    assert!(engine.permanent_position("untapped-target").is_some());
}

#[test]
fn source_power_characteristic_counts_only_its_controllers_permanents() {
    let mut engine = test_engine(2);
    let mut garrison_definition = test_definition("esgaroth-garrison", "Creature - Human Soldier");
    garrison_definition.power = Some("*".to_string());
    garrison_definition.toughness = Some("4".to_string());
    garrison_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": { "kind": "self" },
            "power": {
                "kind": "countPermanents",
                "player": { "kind": "abilityController" },
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
            "toughness": { "kind": "integer", "value": 0 },
        }],
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "esgaroth-garrison",
        garrison_definition,
        "player-0",
    ));
    for index in 0..2 {
        engine.state.players[0].battlefield.push(test_instance(
            &format!("friendly-creature-{index}"),
            test_definition(&format!("friendly-creature-{index}"), "Creature - Test"),
            "player-0",
        ));
    }
    engine.state.players[1].battlefield.push(test_instance(
        "opposing-creature",
        test_definition("opposing-creature", "Creature - Test"),
        "player-1",
    ));

    let garrison = &engine.state.players[0].battlefield[0];
    assert_eq!(engine.current_power(garrison), 3);
    assert_eq!(engine.current_toughness(garrison), 4);
}

#[test]
fn opponent_second_draw_creates_a_token_and_grouped_players_each_draw() {
    let mut engine = test_engine(4);
    let mut splendor_definition = test_definition("gleaming-splendor", "Enchantment");
    splendor_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "cardDrawn",
            "opponentOfSourceController": true,
            "drawOrdinal": { "kind": "integer", "value": 2 },
        },
        "effects": [{
            "kind": "createTokens",
            "controller": { "kind": "abilityController" },
            "quantity": { "kind": "integer", "value": 1 },
            "token": { "kind": "namedToken", "name": "Treasure" },
        }],
    })];
    let splendor = test_instance("gleaming-splendor", splendor_definition, "player-0");
    engine.state.players[0].battlefield.push(splendor.clone());
    let mut provider = EmeritusDecisionProvider;
    engine
        .draw_cards_with_replacements("player-1", 1, &mut provider)
        .expect("opponent draws the first card");
    assert!(engine.state.stack.is_empty());
    engine
        .draw_cards_with_replacements("player-1", 1, &mut provider)
        .expect("opponent draws the second card");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut provider)
        .expect("the ordinal draw trigger resolves");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|permanent| { permanent.definition.name.eq_ignore_ascii_case("Treasure") })
    );

    let initial_hands = engine
        .state
        .players
        .iter()
        .map(|player| player.hand.len())
        .collect::<Vec<_>>();
    let stack_object = StackObject {
        id: "stack:grouped-player-draw".to_string(),
        controller: "player-0".to_string(),
        card: splendor,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([
            (
                "targetPlayers:0".to_string(),
                TargetRef::Player {
                    player_id: "player-0".to_string(),
                },
            ),
            (
                "targetPlayers:1".to_string(),
                TargetRef::Player {
                    player_id: "player-2".to_string(),
                },
            ),
        ]),
    };
    engine
        .execute_effect(
            &json!({
                "kind": "drawCards",
                "player": { "kind": "chosenTargets", "id": "targetPlayers" },
                "count": { "kind": "integer", "value": 1 },
            }),
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("each selected player draws");
    assert_eq!(engine.state.players[0].hand.len(), initial_hands[0] + 1);
    assert_eq!(engine.state.players[2].hand.len(), initial_hands[2] + 1);
    assert_eq!(engine.state.players[3].hand.len(), initial_hands[3]);
}

#[test]
fn move_target_card_can_put_a_selected_card_from_hand_onto_the_battlefield() {
    let mut engine = test_engine(2);
    let historic = test_instance(
        "historic-in-hand",
        test_definition("historic-in-hand", "Legendary Artifact"),
        "player-0",
    );
    engine.state.players[0].hand = vec![historic];
    let gateway = test_instance(
        "gateway",
        test_definition("gateway", "Artifact"),
        "player-0",
    );
    engine.state.stack.push(StackObject {
        id: "stack:gateway".to_string(),
        controller: "player-0".to_string(),
        card: gateway,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "activatedAbility",
            "source": { "kind": "self" },
            "effects": [{
                "kind": "moveTargetCard",
                "card": { "kind": "chosenTarget", "id": "historicPermanent" },
                "to": "battlefield",
                "tapped": false,
                "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
            }],
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "historicPermanent".to_string(),
            TargetRef::Card {
                instance_id: "historic-in-hand".to_string(),
            },
        )]),
    });

    designate_fixture_stack_targets(&mut engine);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("Thran Temporal Gateway ability resolves");

    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0].battlefield.iter().any(|card| {
            card.instance_id == "historic-in-hand" && card.controller == "player-0"
        })
    );
}

#[test]
fn graveyard_activation_enforces_sorcery_timing_and_unearth_exile_rules() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::DeclareAttackers;
    let mut definition = test_definition("unearth-creature", "Creature - Zombie");
    definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "activationZone": "graveyard",
        "activationCondition": { "kind": "sorceryTiming" },
        "costs": [{ "kind": "payMana", "manaCost": "{1}{B}" }],
        "effects": [{
            "kind": "returnAbilitySourceFromGraveyard",
            "tapped": false,
            "grantKeywords": ["haste"],
            "exileAtNextEndStep": true,
            "exileIfLeavesBattlefield": true,
        }],
    })];
    engine.state.players[0].graveyard =
        vec![test_instance("unearth-creature", definition, "player-0")];
    engine.state.players[0].battlefield = vec![
        mana_source("swamp-a", "Basic Land - Swamp", "{B}", None),
        mana_source("swamp-b", "Basic Land - Swamp", "{B}", None),
    ];

    assert!(
        engine
            .legal_priority_actions(0)
            .iter()
            .all(|action| { action.card_instance_id.as_deref() != Some("unearth-creature") })
    );
    engine.state.step = GameStep::PrecombatMain;
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("unearth-creature")
        })
        .expect("unearth is offered at sorcery timing");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .expect("activate unearth");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("resolve unearth");

    let unearthed = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "unearth-creature")
        .expect("source returned to the battlefield");
    assert!(engine.permanent_has_keyword(unearthed, "haste"));
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("exileAtEndStep")
            && modifier["cardInstanceId"] == "unearth-creature"
    }));

    engine
        .return_permanent_to_hand("unearth-creature")
        .expect("attempt to return unearthed permanent");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .all(|card| card.instance_id != "unearth-creature")
    );
    assert!(
        engine.state.players[0]
            .exile
            .iter()
            .any(|card| card.instance_id == "unearth-creature")
    );
    assert!(engine.state.rule_modifiers.iter().all(|modifier| {
        modifier["cardInstanceId"].as_str() != Some("unearth-creature")
            || !matches!(
                value_kind(modifier),
                Some("exileIfLeavesBattlefield" | "exileAtEndStep")
            )
    }));
}

#[test]
fn conditional_combat_keywords_follow_turn_and_attacking_alone_state() {
    let mut engine = test_engine(2);
    let mut adventurer_definition = test_definition("adventurer", "Creature - Human Knight");
    adventurer_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "grantKeyword",
            "objects": { "kind": "self" },
            "keyword": "firstStrike",
            "condition": {
                "kind": "duringControllerTurn",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
        }],
    })];
    let mut malison_definition = test_definition("malison", "Creature - Snake Rogue");
    malison_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "cantBeBlocked",
            "object": { "kind": "self" },
            "condition": { "kind": "sourceAttackingAlone" },
        }],
    })];
    let adventurer = test_instance("adventurer", adventurer_definition, "player-0");
    let malison = test_instance("malison", malison_definition, "player-0");
    let companion = test_instance(
        "companion",
        test_definition("companion", "Creature - Soldier"),
        "player-0",
    );
    let blocker = test_instance(
        "blocker",
        test_definition("blocker", "Creature - Soldier"),
        "player-1",
    );
    engine.state.players[0].battlefield = vec![adventurer, malison, companion];
    engine.state.players[1].battlefield = vec![blocker.clone()];

    assert!(engine.permanent_has_keyword(&engine.state.players[0].battlefield[0], "firstStrike"));
    engine.state.active_player = 1;
    assert!(!engine.permanent_has_keyword(&engine.state.players[0].battlefield[0], "firstStrike"));

    engine.state.active_player = 0;
    engine.state.combat.attackers = vec![DeclaredAttacker {
        attacker_id: "malison".to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    }];
    assert!(!engine.can_block(&blocker, &engine.state.players[0].battlefield[1]));

    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: "companion".to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
    assert!(engine.can_block(&blocker, &engine.state.players[0].battlefield[1]));
}

#[test]
fn class_level_requirement_controls_permanent_rules_and_intrinsic_keywords() {
    let engine = test_engine(2);
    let mut definition = test_definition("test-class", "Enchantment - Class");
    let level_two_keyword = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "minimumClassLevel": 2,
        "ability": { "kind": "flying" },
    });
    definition.rules = vec![level_two_keyword.clone()];
    let mut class = test_instance("test-class", definition, "player-0");

    assert!(!engine.rule_active_for_source(&class, &level_two_keyword));
    assert!(!engine.permanent_has_keyword(&class, "flying"));

    class.counters.insert("classLevel".to_string(), 2);
    assert!(engine.rule_active_for_source(&class, &level_two_keyword));
    assert!(engine.permanent_has_keyword(&class, "flying"));
}

#[test]
fn temporary_colored_hexproof_and_counter_prohibition_affect_live_rules() {
    let mut engine = test_engine(2);
    // Private live-rule fixture: the retired grant transport is not executed.
    engine.state.rule_modifiers.push(json!({
        "kind":"temporaryHexproofFrom","playerId":"player-0","includePlayer":true,
        "permanentIds":["protected-creature"],"from":["blue","black"],
        "expiresAfterTurn":engine.state.turn_number,"sourceCardInstanceId":"protection-spell",
    }));
    engine.state.players[0].battlefield.push(test_instance(
        "protected-creature",
        test_definition("protected-creature", "Creature"),
        "player-0",
    ));
    engine.state.players[0].library.push(test_instance(
        "drawn-card",
        test_definition("drawn-card", "Land"),
        "player-0",
    ));
    // The opponent's blue spell, now in its owner's graveyard.
    let mut blue_spell = test_definition("earlier-blue-spell", "Instant");
    blue_spell.mana_cost = "{U}".to_string();
    engine.state.players[1].graveyard.push(test_instance(
        "earlier-blue-spell",
        blue_spell,
        "player-1",
    ));
    engine.record_event(
        "spellCast",
        Some("player-1".to_string()),
        Some("earlier-blue-spell".to_string()),
        json!({ "colors": ["U"] }),
    );
    let effects = json!([
        {
            "kind": "conditionalEffect",
            // An opponent cast a blue or black spell this turn: the generic
            // spell-cast history filtered by the shared color predicate.
            "condition": {
                "kind": "compare",
                "operator": ">=",
                "left": {
                    "kind": "countEventsThisTurn",
                    "event": "spellCast",
                    "player": {
                        "kind": "opponentsOf",
                        "player": { "kind": "abilityController" },
                    },
                    "where": {
                        "kind": "or",
                        "operands": [
                            { "kind": "colorContains", "value": "blue" },
                            { "kind": "colorContains", "value": "black" },
                        ],
                    },
                },
                "right": { "kind": "integer", "value": 1 },
            },
            "then": [{
                "kind": "drawCards",
                "player": { "kind": "abilityController" },
                "count": { "kind": "integer", "value": 1 },
            }],
            "else": [],
        },
        {
            "kind": "installTemporaryCantBeCountered",
            "player": { "kind": "abilityController" },
            "duration": { "kind": "untilEndOfCurrentTurn" },
        },
    ]);
    let stack_object = StackObject {
        id: "stack:temporary-protection".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "protection-spell",
            test_definition("protection-spell", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("temporary protection effects resolve");

    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "drawn-card")
    );
    assert!(engine.temporary_controlled_spells_cant_be_countered("player-0"));

    let targeted_rule = json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetPermanent",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "destroyPermanent",
            "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
        }],
    });
    let mut blue_spell = test_definition("blue-spell", "Instant");
    blue_spell.mana_cost = "{U}".to_string();
    blue_spell.rules = vec![targeted_rule.clone()];
    assert!(
        engine
            .declarations_for_card(&blue_spell, "player-1")
            .expect("blue spell declarations evaluate")
            .is_empty()
    );

    let mut red_spell = test_definition("red-spell", "Instant");
    red_spell.mana_cost = "{R}".to_string();
    red_spell.rules = vec![targeted_rule];
    assert_eq!(
        engine
            .declarations_for_card(&red_spell, "player-1")
            .expect("red spell declarations evaluate")
            .len(),
        1
    );
}

#[test]
fn optional_counter_payment_creates_and_resolves_a_reflexive_trigger() {
    let mut engine = test_engine(2);
    engine.state.players[0]
        .counters
        .insert("energy".to_string(), 3);
    let source = test_instance(
        "reflexive-source",
        test_definition("reflexive-source", "Creature"),
        "player-0",
    );
    let mut attacker = test_instance(
        "attacking-creature",
        test_definition("attacking-creature", "Creature - Human"),
        "player-0",
    );
    attacker.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield = vec![source.clone(), attacker];
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: "attacking-creature".to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
    let ability = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "reflexiveTriggerCreated", "object": { "kind": "self" } },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetPermanent",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": {
                        "kind": "and",
                        "operands": [
                            { "kind": "isAttacking" },
                            { "kind": "cardTypeContains", "value": "Creature" },
                        ],
                    },
                },
            }],
        },
        "effects": [
            {
                "kind": "putCounters",
                "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
                "counter": "+1/+1",
                "count": { "kind": "integer", "value": 2 },
            },
            {
                "kind": "putCounters",
                "permanent": { "kind": "chosenTarget", "id": "targetPermanent" },
                "counter": "flying",
                "count": { "kind": "integer", "value": 1 },
            },
            {
                "kind": "addSubtypeToPermanent",
                "object": { "kind": "chosenTarget", "id": "targetPermanent" },
                "subtype": "Angel",
                "duration": { "kind": "permanent" },
            },
        ],
    });
    let outer_stack = StackObject {
        id: "stack:outer-trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &json!([{
                "kind": "optionalPayCostCreateReflexiveTrigger",
                "player": { "kind": "abilityController" },
                "cost": {
                    "kind": "payPlayerCounters",
                    "player": { "kind": "abilityController" },
                    "counter": "energy",
                    "count": { "kind": "integer", "value": 3 },
                },
                "ability": ability,
            }]),
            &outer_stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("paying the optional cost creates the reflexive trigger");
    assert_eq!(engine.state.players[0].counters.get("energy"), Some(&0));
    assert_eq!(engine.state.stack.len(), 1);

    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the reflexive trigger resolves");
    let attacker = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "attacking-creature")
        .unwrap();
    assert_eq!(attacker.counters.get("+1/+1"), Some(&2));
    assert_eq!(attacker.counters.get("flying"), Some(&1));
    assert!(type_line_contains(&attacker.definition.type_line, "Angel"));
}

#[test]
fn delve_payment_reduces_generic_mana_and_drives_entry_replacements() {
    let mut engine = test_engine(2);
    let mut spell = test_definition("test-regent", "Creature - Dragon");
    spell.mana_cost = "{5}{U}{U}".to_string();
    spell.rules = vec![
        json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": "delve" },
        }),
        json!({
            "kind": "replacementEffect",
            "source": { "kind": "self" },
            "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
            "replacement": [{
                "kind": "putEnteringCounters",
                "counter": "+1/+1",
                "count": {
                    "kind": "countDecisionCardsMatching",
                    "decisionId": "delveCards",
                    "where": {
                        "kind": "or",
                        "operands": [
                            { "kind": "cardTypeContains", "value": "Instant" },
                            { "kind": "cardTypeContains", "value": "Sorcery" },
                        ],
                    },
                },
            }],
        }),
    ];
    engine.state.players[0].graveyard = vec![
        test_instance(
            "delve-instant",
            test_definition("delve-instant", "Instant"),
            "player-0",
        ),
        test_instance(
            "delve-creature",
            test_definition("delve-creature", "Creature"),
            "player-0",
        ),
    ];
    let decisions = BTreeMap::from([(
        "delveCards".to_string(),
        json!(["delve-instant", "delve-creature"]),
    )]);
    assert_eq!(
        engine.casting_mana_costs(&spell, "player-0", &decisions),
        vec!["{3}{U}{U}".to_string()]
    );
    let action = LegalAction {
        id: "cast:test-regent".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast Test Regent".to_string(),
        card_instance_id: Some("test-regent".to_string()),
        payment_sources: Vec::new(),
        decisions: decisions.clone(),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    };
    // The delve maximum is the generic component of the printed {5}{U}{U}.
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .apply_delve_cost(&action, &spell, 5)
        .expect("delve exiles the declared graveyard cards");
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(engine.state.players[0].exile.len(), 2);

    let mut entering = test_instance("test-regent", spell, "player-0");
    engine
        .apply_enter_replacements_with_decisions(
            &mut entering,
            &mut EmeritusDecisionProvider,
            &decisions,
        )
        .expect("entry replacement reads the cards used to pay delve");
    assert_eq!(entering.counters.get("+1/+1"), Some(&1));
}

#[test]
fn graveyard_leave_triggers_filter_the_cards_that_moved() {
    let mut engine = test_engine(2);
    let mut source = test_instance(
        "graveyard-watcher",
        test_definition("graveyard-watcher", "Creature"),
        "player-0",
    );
    source.definition.rules.push(json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "cardsLeftGraveyard",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Instant" },
        },
        "effects": [{
            "kind": "putCounters",
            "permanent": { "kind": "self" },
            "counter": "+1/+1",
            "count": { "kind": "integer", "value": 1 },
        }],
    }));
    assert!(triggered_event_supported(
        &source.definition.rules[0]["event"]
    ));
    assert!(effect_supported(&source.definition.rules[0]["effects"][0]));
    assert!(triggered_rule_supported(&source.definition.rules[0]));
    engine.state.players[0].battlefield.push(source);
    engine.state.players[0].exile.push(test_instance(
        "moved-creature",
        test_definition("moved-creature", "Creature"),
        "player-0",
    ));
    engine.enqueue_cards_left_graveyard_triggers("player-0", &["moved-creature".to_string()]);
    assert!(engine.state.stack.is_empty());

    engine.state.players[0].exile.push(test_instance(
        "moved-instant",
        test_definition("moved-instant", "Instant"),
        "player-0",
    ));
    assert!(
        engine
            .card_outside_battlefield("moved-instant")
            .is_some_and(|card| matches_card_filter(
                &card.definition,
                &json!({ "kind": "cardTypeContains", "value": "Instant" }),
            ))
    );
    engine.enqueue_cards_left_graveyard_triggers("player-0", &["moved-instant".to_string()]);
    assert_eq!(engine.state.stack.len(), 1);
}

#[test]
fn parsed_conditional_untap_restriction_turns_off_after_enduring_story() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Bombur, Gentle Dreamer".to_string(),
        type_line: "Legendary Creature - Dwarf Citizen".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some(
            "Bombur doesn't untap during your untap step unless you have an enduring story."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the conditional untap restriction parses");
    assert!(rule_is_executable(&rule));

    let mut definition = test_definition(
        "bombur-gentle-dreamer",
        "Legendary Creature - Dwarf Citizen",
    );
    definition.name = "Bombur, Gentle Dreamer".to_string();
    definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "bombur-gentle-dreamer",
        definition,
        "player-0",
    ));
    let bombur = engine.state.players[0].battlefield[0].clone();
    assert!(engine.static_modifier_applies_to("doesNotUntap", &bombur));

    engine.state.rule_modifiers.push(json!({
        "kind": "enduringStory",
        "playerId": "player-0",
    }));
    assert!(!engine.static_modifier_applies_to("doesNotUntap", &bombur));
}

#[test]
fn any_player_second_spell_trigger_counts_each_player_independently() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Shirriff".to_string(),
        type_line: "Legendary Creature - Halfling Rogue".to_string(),
        mana_cost: Some("{W}{B}".to_string()),
        oracle_text: Some(
            "Whenever a player casts their second spell each turn, you lose 1 life and create a Treasure token. (It's an artifact with \"{T}, Sacrifice this token: Add one mana of any color.\")"
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the any-player ordinal trigger parses");
    assert!(rule_is_executable(&rule));

    let mut shirriff_definition =
        test_definition("test-shirriff", "Legendary Creature - Halfling Rogue");
    shirriff_definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance(
        "test-shirriff",
        shirriff_definition,
        "player-0",
    )];
    let initial_life = engine.state.players[0].life;

    for (player, spell_name, should_trigger) in [
        ("player-0", "controller-first", false),
        ("player-0", "controller-second", true),
        ("player-1", "opponent-first", false),
        ("player-1", "opponent-second", true),
        ("player-1", "opponent-third", false),
    ] {
        let spell = test_definition(spell_name, "Instant");
        engine.record_event(
            "spellCast",
            Some(player.to_string()),
            Some(spell_name.to_string()),
            json!({ "typeLine": spell.type_line.clone(), "cardName": spell.name.clone() }),
        );
        engine.enqueue_spell_cast_triggers(player, &spell, &BTreeMap::new());
        assert_eq!(
            !engine.state.stack.is_empty(),
            should_trigger,
            "unexpected trigger state after {spell_name}",
        );
        if should_trigger {
            engine
                .resolve_top_stack(&mut EmeritusDecisionProvider)
                .expect("the ordinal spell trigger resolves");
        }
    }

    assert_eq!(engine.state.players[0].life, initial_life - 2);
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|permanent| permanent.definition.name.eq_ignore_ascii_case("Treasure"))
            .count(),
        2,
    );
}

#[test]
fn parsed_modal_type_addition_and_keyword_change_the_target_until_end_of_turn() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Sunlight".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{1}{W}".to_string()),
        oracle_text: Some(
            "Choose one \u{2014}\n\u{2022} Destroy target creature with power 4 or greater.\n\u{2022} Until end of turn, target creature becomes an artifact in addition to its other types and gains indestructible. (Damage and effects that say \"destroy\" don't destroy it.)"
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the modal type-changing spell parses");
    assert!(rule_is_executable(&rule));

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "sunlight-target",
        test_definition("sunlight-target", "Creature - Dwarf"),
        "player-0",
    ));
    let stack_object = StackObject {
        id: "stack:test-sunlight".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "test-sunlight",
            test_definition("test-sunlight", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::from([("chosenModes".to_string(), json!(["mode2"]))]),
        targets: BTreeMap::from([(
            "mode2:targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: "sunlight-target".to_string(),
            },
        )]),
    };
    let mut resolution_decisions = stack_object.decisions.clone();
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut resolution_decisions,
        &mut EmeritusDecisionProvider,
    )
    .expect("the selected type-changing mode executes");

    let (player_index, card_index) = engine.permanent_position("sunlight-target").unwrap();
    let target = &engine.state.players[player_index].battlefield[card_index];
    assert!(engine.permanent_has_card_type(target, "Creature"));
    assert!(engine.permanent_has_card_type(target, "Artifact"));
    assert!(has_keyword(&target.definition, "indestructible"));
}

#[test]
fn parsed_non_hand_reduction_uses_the_declared_cast_source_zone() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Zone Reducer".to_string(),
        type_line: "Creature - Rogue".to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some(
            "Spells you cast from anywhere other than your hand cost {1} less to cast.".to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the source-zone reduction parses");
    assert!(rule_is_executable(&rule));

    let mut reducer_definition = test_definition("zone-reducer", "Creature - Rogue");
    reducer_definition.rules = vec![rule];
    let mut spell_definition = test_definition("zone-spell", "Sorcery");
    spell_definition.mana_cost = "{2}{U}".to_string();
    spell_definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "zone-reducer",
        reducer_definition,
        "player-0",
    ));

    let hand_decisions = BTreeMap::from([(
        "castSourceZone".to_string(),
        Value::String("hand".to_string()),
    )]);
    let graveyard_decisions = BTreeMap::from([(
        "castSourceZone".to_string(),
        Value::String("graveyard".to_string()),
    )]);
    assert_eq!(
        engine.casting_mana_costs(&spell_definition, "player-0", &hand_decisions)[0],
        "{2}{U}"
    );
    assert_eq!(
        engine.casting_mana_costs(&spell_definition, "player-0", &graveyard_decisions)[0],
        "{1}{U}"
    );
}

#[test]
fn parsed_counter_or_loot_modal_executes_each_selected_mode() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Confusticate".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{2}{U}".to_string()),
        oracle_text: Some(
            "Choose one \u{2014}\n\u{2022} Counter target spell unless its controller pays {4}.\n\u{2022} Draw two cards, then discard a card."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the counter-or-loot modal parses");
    assert!(rule_is_executable(&rule));

    let mut counter_engine = test_engine(2);
    counter_engine.state.players[1].graveyard.clear();
    counter_engine.state.stack.push(StackObject {
        id: "stack:modal-target".to_string(),
        controller: "player-1".to_string(),
        card: test_instance(
            "modal-target",
            test_definition("modal-target", "Sorcery"),
            "player-1",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let counter_spell = StackObject {
        id: "stack:test-confusticate".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "test-confusticate",
            test_definition("test-confusticate", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::from([("chosenModes".to_string(), json!(["mode1"]))]),
        // The parser declares the countered spell as `mode1:targetSpell`.
        targets: BTreeMap::from([(
            "mode1:targetSpell".to_string(),
            TargetRef::StackObject {
                stack_id: "stack:modal-target".to_string(),
            },
        )]),
    };
    let mut counter_decisions = counter_spell.decisions.clone();
    execute_effects_at_resolution_start(
        &mut counter_engine,
        &rule["effects"],
        &counter_spell,
        &mut BTreeMap::new(),
        &mut counter_decisions,
        &mut EmeritusDecisionProvider,
    )
    .expect("the selected counter mode executes");
    assert!(counter_engine.state.stack.is_empty());
    assert!(
        counter_engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "modal-target")
    );

    let mut loot_engine = test_engine(2);
    loot_engine.state.players[0].hand.clear();
    loot_engine.state.players[0].library = vec![
        test_instance(
            "modal-draw-a",
            test_definition("modal-draw-a", "Creature - Scout"),
            "player-0",
        ),
        test_instance(
            "modal-draw-b",
            test_definition("modal-draw-b", "Land"),
            "player-0",
        ),
    ];
    let loot_spell = StackObject {
        id: "stack:test-confusticate-loot".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "test-confusticate-loot",
            test_definition("test-confusticate-loot", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::from([("chosenModes".to_string(), json!(["mode2"]))]),
        targets: BTreeMap::new(),
    };
    let mut loot_decisions = loot_spell.decisions.clone();
    loot_engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    loot_engine
        .execute_effects(
            &rule["effects"],
            &loot_spell,
            &mut BTreeMap::new(),
            &mut loot_decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("the selected draw-discard mode executes");
    assert_eq!(loot_engine.state.players[0].hand.len(), 1);
    assert_eq!(loot_engine.state.players[0].graveyard.len(), 1);
}

#[test]
fn parsed_total_flying_power_reduces_only_the_spells_generic_mana() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "The Lord of the Eagles".to_string(),
        type_line: "Legendary Creature - Bird Noble".to_string(),
        mana_cost: Some("{5}{U}".to_string()),
        oracle_text: Some(
            "This spell costs {X} less to cast, where X is the total power of creatures you control with flying."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the total-flying-power reduction parses");
    assert!(rule_is_executable(&rule));

    let flying_rule = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "flying" },
    });
    let mut first_definition = test_definition("eagle-power-a", "Creature - Bird");
    first_definition.rules = vec![flying_rule.clone()];
    let mut first = test_instance("eagle-power-a", first_definition, "player-0");
    first.counters.insert("+1/+1".to_string(), 1);
    let mut second_definition = test_definition("eagle-power-b", "Creature - Bird");
    second_definition.rules = vec![flying_rule];
    let second = test_instance("eagle-power-b", second_definition, "player-0");
    let mut grounded_definition = test_definition("eagle-grounded", "Creature - Giant");
    grounded_definition.power = Some("20".to_string());
    let grounded = test_instance("eagle-grounded", grounded_definition, "player-0");

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![first, second, grounded];
    let mut spell = test_definition("lord-of-eagles", "Legendary Creature - Bird Noble");
    spell.mana_cost = "{5}{U}".to_string();
    spell.rules = vec![rule];

    assert_eq!(
        engine.casting_mana_costs(&spell, "player-0", &BTreeMap::new()),
        vec!["{U}".to_string()]
    );
}

#[test]
fn parsed_targeted_sacrifice_is_chosen_by_the_target_opponent() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Crude Bent Blade".to_string(),
        type_line: "Artifact - Equipment".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(
            "When this Equipment enters, target opponent sacrifices a creature of their choice."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the targeted sacrifice entry ability parses");
    assert!(rule_is_executable(&rule));

    let blade = test_instance(
        "crude-bent-blade",
        test_definition("crude-bent-blade", "Artifact - Equipment"),
        "player-0",
    );
    let creature = test_instance(
        "blade-sacrifice",
        test_definition("blade-sacrifice", "Creature - Orc"),
        "player-1",
    );
    let artifact = test_instance(
        "blade-kept-artifact",
        test_definition("blade-kept-artifact", "Artifact"),
        "player-1",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![blade.clone()];
    engine.state.players[1].battlefield = vec![creature, artifact];
    let trigger = StackObject {
        id: "stack:crude-bent-blade".to_string(),
        controller: "player-0".to_string(),
        card: blade,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &trigger,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the target opponent chooses and sacrifices the matching permanent");

    assert!(engine.permanent_position("blade-sacrifice").is_none());
    assert!(engine.permanent_position("blade-kept-artifact").is_some());
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "blade-sacrifice")
    );
}

#[test]
fn parsed_morbid_casting_reduction_changes_cost_only_after_a_creature_dies() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Dreaded Bat-Cloud".to_string(),
        type_line: "Creature - Bat Horror".to_string(),
        mana_cost: Some("{5}{B}".to_string()),
        oracle_text: Some(
            "This spell costs {3} less to cast if a creature died this turn.".to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the conditional casting reduction parses");
    assert!(rule_is_executable(&rule));
    let mut spell_definition = test_definition("dreaded-bat-cloud", "Creature - Bat Horror");
    spell_definition.mana_cost = "{5}{B}".to_string();
    spell_definition.rules = vec![rule];

    let mut engine = test_engine(2);
    let decisions = BTreeMap::new();
    assert_eq!(
        engine.casting_mana_costs(&spell_definition, "player-0", &decisions),
        vec!["{5}{B}".to_string()]
    );

    engine.state.players[0].battlefield.push(test_instance(
        "morbid-artifact",
        test_definition("morbid-artifact", "Artifact"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture permanent is admitted");
    engine
        .move_permanent_to_graveyard("morbid-artifact", "destroyed")
        .expect("the noncreature permanent leaves the battlefield");
    assert_eq!(
        engine.casting_mana_costs(&spell_definition, "player-0", &decisions),
        vec!["{5}{B}".to_string()],
        "a noncreature death event does not satisfy the creature filter"
    );

    engine.state.players[1].battlefield.push(test_instance(
        "morbid-creature",
        test_definition("morbid-creature", "Creature - Elf"),
        "player-1",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture permanent is admitted");
    engine
        .move_permanent_to_graveyard("morbid-creature", "destroyed")
        .expect("the creature dies");
    assert_eq!(
        engine.casting_mana_costs(&spell_definition, "player-0", &decisions),
        vec!["{2}{B}".to_string()]
    );
}

fn no_lands_rules(
    card_name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    oracle_text: &str,
) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: card_name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: mana_cost.map(str::to_string),
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{card_name} should parse");
    parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("every ability has a rule"))
        .inspect(|rule| assert!(rule_is_executable(rule)))
        .collect()
}

#[test]
fn misty_rainforest_only_gains_mana_actions_from_real_subtype_effects() {
    let misty_rules = no_lands_rules(
        "Misty Rainforest",
        "Land",
        None,
        "{T}, Pay 1 life, Sacrifice this land: Search your library for a Forest or Island card, put it onto the battlefield, then shuffle.",
    );
    let mut misty_definition = test_definition("misty-rainforest", "Land");
    misty_definition.name = "Misty Rainforest".to_string();
    misty_definition.rules = misty_rules;
    let misty = test_instance("misty-rainforest", misty_definition, "player-0");
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![misty.clone()];

    let intrinsic_actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some("misty-rainforest"))
        .collect::<Vec<_>>();
    assert_eq!(intrinsic_actions.len(), 1);
    assert_eq!(intrinsic_actions[0].kind, ActionKind::ActivateAbility);
    assert_ne!(
        intrinsic_actions[0]
            .decisions
            .get("manaAbility")
            .and_then(Value::as_bool),
        Some(true)
    );

    let yavimaya_rules = no_lands_rules(
        "Yavimaya, Cradle of Growth",
        "Legendary Land",
        None,
        "Each land is a Forest in addition to its other land types.",
    );
    let mut yavimaya_definition = test_definition("yavimaya-cradle-of-growth", "Legendary Land");
    yavimaya_definition.rules = yavimaya_rules;
    engine.state.players[0].battlefield.push(test_instance(
        "yavimaya-cradle-of-growth",
        yavimaya_definition,
        "player-0",
    ));
    let modified_actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some("misty-rainforest"))
        .collect::<Vec<_>>();
    assert!(modified_actions.iter().any(|action| {
        action.decisions.get("manaAbility").and_then(Value::as_bool) == Some(true)
            && action.decisions["manaProduced"] == json!(["G"])
    }));
    assert!(modified_actions.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.decisions.get("manaAbility").and_then(Value::as_bool) != Some(true)
    }));
}

#[test]
fn parsed_two_target_attachment_moves_the_declared_equipment() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Iron Hills Stalwart".to_string(),
        type_line: "Creature - Dwarf Warrior".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some(
            "When this creature enters, attach target Equipment you control to up to one target creature you control."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the two-target attachment trigger parses");
    assert!(rule_is_executable(&rule));

    let equipment = test_instance(
        "stalwart-equipment",
        test_definition("stalwart-equipment", "Artifact - Equipment"),
        "player-0",
    );
    let recipient = test_instance(
        "stalwart-recipient",
        test_definition("stalwart-recipient", "Creature - Dwarf"),
        "player-0",
    );
    let source = test_instance(
        "iron-hills-stalwart",
        test_definition("iron-hills-stalwart", "Creature - Dwarf Warrior"),
        "player-0",
    );
    let targets = BTreeMap::from([
        // The parser declares the Equipment and the creature in order.
        (
            "targetPermanent1".to_string(),
            TargetRef::Permanent {
                instance_id: "stalwart-equipment".to_string(),
            },
        ),
        (
            "targetPermanent2".to_string(),
            TargetRef::Permanent {
                instance_id: "stalwart-recipient".to_string(),
            },
        ),
    ]);
    let stack_object = StackObject {
        id: "stack:iron-hills-stalwart".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![equipment, recipient];
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([rule["effects"][0].clone()]),
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the declared Equipment attachment executes");

    assert_eq!(
        engine.state.players[0].battlefield[0]
            .attached_to
            .as_deref(),
        Some("stalwart-recipient")
    );
}

#[test]
fn parsed_optional_counted_discard_draw_mutates_live_zones() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Ragged Short Spear".to_string(),
        type_line: "Artifact - Equipment".to_string(),
        mana_cost: Some("{1}{R}".to_string()),
        oracle_text: Some(
            "When this Equipment enters, you may discard a card. If you do, draw two cards."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the optional discard trigger parses");
    assert!(rule_is_executable(&rule));

    let source = test_instance(
        "ragged-short-spear",
        test_definition("ragged-short-spear", "Artifact - Equipment"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:ragged-short-spear".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![test_instance(
        "discarded-card",
        test_definition("discarded-card", "Land"),
        "player-0",
    )];
    engine.state.players[0].library = (0..2)
        .map(|index| {
            test_instance(
                &format!("spear-draw-{index}"),
                test_definition(&format!("spear-draw-{index}"), "Instant"),
                "player-0",
            )
        })
        .collect();

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effect(
            &rule["effects"][0],
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the optional discard and linked draw execute");

    assert_eq!(engine.state.players[0].graveyard.len(), 1);
    assert_eq!(
        engine.state.players[0].graveyard[0].instance_id,
        "discarded-card"
    );
    assert_eq!(engine.state.players[0].hand.len(), 2);
    assert!(engine.state.players[0].library.is_empty());
}

#[test]
fn parsed_top_library_exile_installs_a_live_play_permission() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Snowslope Hunter".to_string(),
        type_line: "Creature - Dwarf Warrior".to_string(),
        mana_cost: Some("{3}{R}".to_string()),
        oracle_text: Some(
            "Sacrifice another creature or artifact: Exile the top card of your library. You may play it until the end of your next turn. Activate only during your turn and only once each turn."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the restricted impulse activation parses");
    assert!(rule_is_executable(&rule));
    assert_eq!(rule["activationCondition"]["kind"], "duringControllerTurn");
    assert_eq!(rule["activationLimit"]["kind"], "oncePerTurn");

    let source = test_instance(
        "snowslope-hunter",
        test_definition("snowslope-hunter", "Creature - Dwarf Warrior"),
        "player-0",
    );
    let stack_object = StackObject {
        id: "stack:snowslope-hunter".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut engine = test_engine(2);
    engine.state.turn_number = 3;
    engine.state.players[0].library = vec![test_instance(
        "exiled-impulse-card",
        test_definition("exiled-impulse-card", "Sorcery"),
        "player-0",
    )];

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the top-card exile and linked permission execute");

    assert!(engine.state.players[0].library.is_empty());
    assert_eq!(
        engine.state.players[0].exile[0].instance_id,
        "exiled-impulse-card"
    );
    assert!(engine.state.permissions.iter().any(|permission| {
        permission["action"] == "play"
            && permission["cardInstanceId"] == "exiled-impulse-card"
            && permission["playerId"] == "player-0"
            && permission["expiresAfterTurn"]
                .as_u64()
                .is_some_and(|turn| turn > 3)
    }));
}

#[test]
fn combined_mana_restriction_accepts_matching_spells_and_ability_sources_only() {
    let restriction = json!({
        "kind": "castSpellOrActivateAbility",
        "where": { "kind": "subtypeContains", "value": "Elf" },
    });
    let mut engine = test_engine(2);
    engine.state.players[0].mana_pool.push(FloatingMana {
        symbol: "G".to_string(),
        spend_restriction: Some(restriction),
    });
    let excluded = CostReservations::new();
    let elf = test_definition("eligible-elf", "Creature - Elf Druid");
    let goblin = test_definition("ineligible-goblin", "Creature - Goblin");

    assert!(
        engine
            .payment_for_mana_costs(0, &["{G}".to_string()], &excluded, Some(&elf))
            .is_some()
    );
    assert!(
        engine
            .payment_for_mana_costs(0, &["{G}".to_string()], &excluded, Some(&goblin))
            .is_none()
    );
    assert!(
        engine
            .payment_for_activation_mana_costs(0, &["{G}".to_string()], &excluded, &elf)
            .is_some()
    );
    assert!(
        engine
            .payment_for_activation_mana_costs(0, &["{G}".to_string()], &excluded, &goblin)
            .is_none()
    );
}

#[test]
fn parsed_each_combat_group_modifiers_execute_with_multiplayer_scopes() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Warlord".to_string(),
        type_line: "Legendary Creature - Goblin Warrior".to_string(),
        mana_cost: Some("{3}{R}".to_string()),
        oracle_text: Some(
            "At the beginning of each combat, other Goblins and Orcs you control get +2/+2 until end of turn. Creatures your opponents control get -1/-1 until end of turn."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the each-combat group modifier parses");
    assert!(rule_is_executable(&rule));

    let mut source_definition =
        test_definition("test-warlord", "Legendary Creature - Goblin Warrior");
    source_definition.rules = vec![rule.clone()];
    let source = test_instance("test-warlord", source_definition, "player-0");
    let mut engine = test_engine(3);
    engine.state.players[0].battlefield = vec![
        source.clone(),
        test_instance(
            "allied-orc",
            test_definition("allied-orc", "Creature - Orc Soldier"),
            "player-0",
        ),
        test_instance(
            "allied-human",
            test_definition("allied-human", "Creature - Human Soldier"),
            "player-0",
        ),
    ];
    engine.state.players[1].battlefield = vec![test_instance(
        "enemy-one",
        test_definition("enemy-one", "Creature - Elf"),
        "player-1",
    )];
    engine.state.players[2].battlefield = vec![test_instance(
        "enemy-two",
        test_definition("enemy-two", "Creature - Dwarf"),
        "player-2",
    )];
    let stack_object = StackObject {
        id: "stack:test-warlord".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("both multiplayer group modifiers resolve");

    let modifier = |instance_id: &str| {
        let (player, card) = engine
            .permanent_position(instance_id)
            .expect("test permanent remains on the battlefield");
        let permanent = &engine.state.players[player].battlefield[card];
        (permanent.power_modifier, permanent.toughness_modifier)
    };
    assert_eq!(modifier("test-warlord"), (0, 0));
    assert_eq!(modifier("allied-orc"), (2, 2));
    assert_eq!(modifier("allied-human"), (0, 0));
    assert_eq!(modifier("enemy-one"), (-1, -1));
    assert_eq!(modifier("enemy-two"), (-1, -1));
}

#[test]
fn filtered_and_solo_attack_events_and_stack_stats_execute_their_constraints() {
    let filtered = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Seer".to_string(),
        type_line: "Creature - Elf Noble".to_string(),
        mana_cost: Some("{2}{G}".to_string()),
        oracle_text: Some("Whenever you attack with one or more Elves, scry 1.".to_string()),
        layout: None,
        faces: Vec::new(),
    });
    let filtered_rule = filtered.abilities[0]
        .rule
        .clone()
        .expect("filtered attack trigger parses");
    let mut seer_definition = test_definition("test-seer", "Creature - Elf Noble");
    seer_definition.rules = vec![filtered_rule];
    let seer = test_instance("test-seer", seer_definition, "player-0");
    let elf = test_instance(
        "elf-attacker",
        test_definition("elf-attacker", "Creature - Elf Warrior"),
        "player-0",
    );
    let human = test_instance(
        "human-attacker",
        test_definition("human-attacker", "Creature - Human Warrior"),
        "player-0",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![seer, elf, human];
    engine.enqueue_declared_attacker_triggers(&["human-attacker".to_string()]);
    assert!(engine.state.stack.is_empty());
    engine.enqueue_declared_attacker_triggers(&["elf-attacker".to_string()]);
    assert_eq!(engine.state.stack.len(), 1);

    let solo = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Ring".to_string(),
        type_line: "Artifact - Equipment".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(
            "Whenever equipped creature attacks alone, you draw a card and you lose 1 life."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let solo_rule = solo.abilities[0]
        .rule
        .clone()
        .expect("solo attached attack trigger parses");
    let mut ring_definition = test_definition("test-ring", "Artifact - Equipment");
    ring_definition.rules = vec![solo_rule];
    let mut ring = test_instance("test-ring", ring_definition, "player-0");
    ring.attached_to = Some("equipped-attacker".to_string());
    let equipped = test_instance(
        "equipped-attacker",
        test_definition("equipped-attacker", "Creature - Halfling"),
        "player-0",
    );
    let companion = test_instance(
        "companion-attacker",
        test_definition("companion-attacker", "Creature - Soldier"),
        "player-0",
    );
    let mut solo_engine = test_engine(2);
    solo_engine.state.players[0].battlefield =
        vec![ring.clone(), equipped.clone(), companion.clone()];
    solo_engine.enqueue_declared_attacker_triggers(&["equipped-attacker".to_string()]);
    assert_eq!(solo_engine.state.stack.len(), 1);

    let mut group_engine = test_engine(2);
    group_engine.state.players[0].battlefield = vec![ring, equipped, companion];
    group_engine.enqueue_declared_attacker_triggers(&[
        "equipped-attacker".to_string(),
        "companion-attacker".to_string(),
    ]);
    assert!(group_engine.state.stack.is_empty());

    let mut small_creature = test_definition("small-creature", "Creature - Faerie");
    small_creature.power = Some("1".to_string());
    small_creature.toughness = Some("3".to_string());
    let filter = json!({
        "kind": "and",
        "operands": [
            { "kind": "cardTypeContains", "value": "Creature" },
            {
                "kind": "or",
                "operands": [
                    {
                        "kind": "compare",
                        "operator": "<=",
                        "left": { "kind": "powerOf", "object": { "kind": "candidate" } },
                        "right": { "kind": "integer", "value": 2 },
                    },
                    {
                        "kind": "compare",
                        "operator": "<=",
                        "left": { "kind": "toughnessOf", "object": { "kind": "candidate" } },
                        "right": { "kind": "integer", "value": 2 },
                    },
                ],
            },
        ],
    });
    assert!(stack_filter_supported(&filter));
    assert!(matches_stack_filter(&small_creature, &filter));
    small_creature.power = Some("3".to_string());
    assert!(!matches_stack_filter(&small_creature, &filter));
}

#[test]
fn player_protection_entry_trigger_requires_the_source_to_have_been_cast() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Relic".to_string(),
        type_line: "Legendary Artifact".to_string(),
        mana_cost: Some("{4}".to_string()),
        oracle_text: Some(
            "When Test Relic enters, if you cast it, you gain protection from everything until your next turn."
                .to_string(),
        ),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0]
        .rule
        .clone()
        .expect("the conditional entry trigger parses");
    assert!(rule_is_executable(&rule));

    let resolve = |was_cast: bool| {
        let mut engine = test_engine(2);
        let mut source = test_instance(
            "test-relic",
            test_definition("test-relic", "Legendary Artifact"),
            "player-0",
        );
        if was_cast {
            source.flags.insert("wasCast".to_string(), true);
        }
        engine.state.stack.push(StackObject {
            id: format!("stack:protection:{was_cast}"),
            controller: "player-0".to_string(),
            card: source,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("triggeredAbility".to_string()),
            ability_rule: Some(rule.clone()),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        });
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the conditional entry trigger resolves");
        engine
    };

    let cast_engine = resolve(true);
    assert!(cast_engine.state.rule_modifiers.iter().any(|modifier| {
        value_kind(modifier) == Some("protectionFromEverything")
            && modifier["playerId"] == "player-0"
            && modifier["expiresAtTurnStart"] == "player-0"
    }));
    let uncast_engine = resolve(false);
    assert!(
        uncast_engine
            .state
            .rule_modifiers
            .iter()
            .all(|modifier| value_kind(modifier) != Some("protectionFromEverything"))
    );
}

#[test]
fn ring_temptation_levels_drive_bearer_combat_rules() {
    let bearer = test_instance(
        "ring-bearer",
        test_definition("ring-bearer", "Creature - Halfling"),
        "player-0",
    );
    let mut stronger_blocker = test_instance(
        "stronger-blocker",
        test_definition("stronger-blocker", "Creature - Orc"),
        "player-1",
    );
    stronger_blocker.definition.power = Some("3".to_string());
    stronger_blocker.definition.toughness = Some("3".to_string());
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![bearer.clone()];
    engine.state.players[1].battlefield = vec![stronger_blocker.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack_object = StackObject {
        id: "stack:ring-temptation".to_string(),
        controller: "player-0".to_string(),
        card: bearer.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let temptation = json!({
        "kind": "temptWithRing",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    for _ in 0..4 {
        engine
            .execute_effect(
                &temptation,
                None,
                &stack_object,
                &mut BTreeMap::new(),
                &mut BTreeMap::new(),
                &mut EmeritusDecisionProvider,
            )
            .expect("the Ring temptation resolves");
    }
    let bearer = &engine.state.players[0].battlefield[0];
    assert_eq!(engine.ring_bearer_level(bearer), 4);
    assert!(engine.permanent_matches_effective_filter(bearer, &json!({ "kind": "isLegendary" })));
    assert!(!engine.can_block(&stronger_blocker, bearer));

    let original_hand_size = engine.state.players[0].hand.len();
    let original_graveyard_size = engine.state.players[0].graveyard.len();
    engine.enqueue_declared_attacker_triggers(&["ring-bearer".to_string()]);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the Ring-bearer's attack loot resolves");
    assert_eq!(engine.state.players[0].hand.len(), original_hand_size);
    assert_eq!(
        engine.state.players[0].graveyard.len(),
        original_graveyard_size + 1
    );

    engine.enqueue_ring_bearer_blocked_trigger("ring-bearer", "stronger-blocker");
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the blocked Ring-bearer trigger resolves");
    assert!(engine.permanent_position("stronger-blocker").is_some());
    engine
        .process_end_combat_exiles(None)
        .expect("end of combat sacrifices the blocking creature");
    assert!(engine.permanent_position("stronger-blocker").is_none());
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "stronger-blocker")
    );

    engine.enqueue_combat_damage_to_player_triggers("ring-bearer", "player-1", 2);
    assert_eq!(engine.state.stack.len(), 1);
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the Ring-bearer's player-damage trigger resolves");
    assert_eq!(engine.state.players[1].life, 17);
}

#[path = "tests/granted_ability_runtime.rs"]
mod granted_ability_runtime;

#[path = "tests/backup_keyword_runtime.rs"]
mod backup_keyword_runtime;

#[path = "tests/quantified_player_sacrifice_runtime.rs"]
mod quantified_player_sacrifice_runtime;

#[path = "tests/player_population_designation_runtime.rs"]
mod player_population_designation_runtime;

#[path = "tests/resolution_object_choice_runtime.rs"]
mod resolution_object_choice_runtime;

#[path = "tests/choose_instruction_domains_runtime.rs"]
mod choose_instruction_domains_runtime;

#[path = "tests/chosen_operand_runtime.rs"]
mod chosen_operand_runtime;

#[path = "tests/quantity_result_reuse_runtime.rs"]
mod quantity_result_reuse_runtime;

#[path = "tests/player_action_sacrifice_runtime.rs"]
mod player_action_sacrifice_runtime;

#[path = "tests/subject_verb_actions_runtime.rs"]
mod subject_verb_actions_runtime;

#[path = "tests/performer_subjects_runtime.rs"]
mod performer_subjects_runtime;

#[path = "tests/player_performers_runtime.rs"]
mod player_performers_runtime;

#[path = "tests/player_control_runtime.rs"]
mod player_control_runtime;

#[path = "tests/extra_turn_runtime.rs"]
mod extra_turn_runtime;

#[path = "tests/skipped_turn_replacement_runtime.rs"]
mod skipped_turn_replacement_runtime;

#[path = "tests/shuffled_pile_runtime.rs"]
mod shuffled_pile_runtime;

#[path = "tests/created_turn_runtime.rs"]
mod created_turn_runtime;

#[path = "tests/player_designations_runtime.rs"]
mod player_designations_runtime;

#[path = "tests/combat_status_rules_runtime.rs"]
mod combat_status_rules_runtime;

#[path = "tests/combat_damage_priority_runtime.rs"]
mod combat_damage_priority_runtime;
#[path = "tests/left_combat_runtime.rs"]
mod left_combat_runtime;

#[path = "tests/verb_lexicon_rows_runtime.rs"]
mod verb_lexicon_rows_runtime;

#[path = "tests/random_outcome_runtime.rs"]
mod random_outcome_runtime;

#[path = "tests/antecedent_registry_b16_runtime.rs"]
mod antecedent_registry_b16_runtime;
#[path = "tests/antecedent_registry_b17_runtime.rs"]
mod antecedent_registry_b17_runtime;
#[path = "tests/choice_quantity_runtime.rs"]
mod choice_quantity_runtime;
#[path = "tests/choose_instruction_runtime.rs"]
mod choose_instruction_runtime;
#[path = "tests/clause_subject_cells_runtime.rs"]
mod clause_subject_cells_runtime;
#[path = "tests/combat_restriction_family_runtime.rs"]
mod combat_restriction_family_runtime;
#[path = "tests/command_zone_face_statics_runtime.rs"]
mod command_zone_face_statics_runtime;
#[path = "tests/command_zone_variants_runtime.rs"]
mod command_zone_variants_runtime;
#[path = "tests/damage_prevention_runtime.rs"]
mod damage_prevention_runtime;
#[path = "tests/described_object_anchor_runtime.rs"]
mod described_object_anchor_runtime;
#[path = "tests/engine_gaps_lane_b13_runtime.rs"]
mod engine_gaps_lane_b13_runtime;
#[path = "tests/engine_gaps_lane_b14_runtime.rs"]
mod engine_gaps_lane_b14_runtime;
#[path = "tests/engine_gaps_lane_b17_runtime.rs"]
mod engine_gaps_lane_b17_runtime;
#[path = "tests/engine_gaps_lane_b18_runtime.rs"]
mod engine_gaps_lane_b18_runtime;
#[path = "tests/engine_gaps_lane_runtime.rs"]
mod engine_gaps_lane_runtime;
#[path = "tests/equal_amount_reflexive_runtime.rs"]
mod equal_amount_reflexive_runtime;
#[path = "tests/event_replacement_runtime.rs"]
mod event_replacement_runtime;
#[path = "tests/guard_other_exclusion_runtime.rs"]
mod guard_other_exclusion_runtime;
#[path = "tests/intervening_if_condition_runtime.rs"]
mod intervening_if_condition_runtime;
#[path = "tests/leveler_band_runtime.rs"]
mod leveler_band_runtime;
#[path = "tests/numeric_quantities_runtime.rs"]
mod numeric_quantities_runtime;
#[path = "tests/object_condition_cost_paid_runtime.rs"]
mod object_condition_cost_paid_runtime;
#[path = "tests/object_query_runtime.rs"]
mod object_query_runtime;
#[path = "tests/object_relation_runtime.rs"]
mod object_relation_runtime;
#[path = "tests/object_subject_effect_clauses_runtime.rs"]
mod object_subject_effect_clauses_runtime;
#[path = "tests/period_history_runtime.rs"]
mod period_history_runtime;
#[path = "tests/player_quantified_condition_runtime.rs"]
mod player_quantified_condition_runtime;
#[path = "tests/player_relative_cast_history_runtime.rs"]
mod player_relative_cast_history_runtime;
#[path = "tests/protection_quality_runtime.rs"]
mod protection_quality_runtime;
#[path = "tests/selector_qualifiers_relations_runtime.rs"]
mod selector_qualifiers_relations_runtime;
#[path = "tests/sequence_tails_durations_runtime.rs"]
mod sequence_tails_durations_runtime;
#[path = "tests/shared_object_query_atoms_runtime.rs"]
mod shared_object_query_atoms_runtime;
#[path = "tests/source_combat_restriction_runtime.rs"]
mod source_combat_restriction_runtime;
#[path = "tests/spell_set_grant_runtime.rs"]
mod spell_set_grant_runtime;
#[path = "tests/stack_and_damage_cells_runtime.rs"]
mod stack_and_damage_cells_runtime;
#[path = "tests/static_frame_runtime.rs"]
mod static_frame_runtime;
#[path = "tests/trigger_count_limit_runtime.rs"]
mod trigger_count_limit_runtime;
#[path = "tests/triggered_mana_runtime.rs"]
mod triggered_mana_runtime;
#[path = "tests/where_x_declaration_runtime.rs"]
mod where_x_declaration_runtime;

#[path = "tests/could_enchant_relation_runtime.rs"]
mod could_enchant_relation_runtime;

#[path = "tests/observed_collections_b18_runtime.rs"]
mod observed_collections_b18_runtime;

#[path = "tests/lowering_scopes_durations_b19_runtime.rs"]
mod lowering_scopes_durations_b19_runtime;

#[path = "tests/stack_object_subjects_runtime.rs"]
mod stack_object_subjects_runtime;

#[path = "tests/choice_procedures_piles_villainous_b26_runtime.rs"]
mod choice_procedures_piles_villainous_b26_runtime;
#[path = "tests/choice_procedures_vote_b23_runtime.rs"]
mod choice_procedures_vote_b23_runtime;
#[path = "tests/clause_subject_verb_cells_b19_runtime.rs"]
mod clause_subject_verb_cells_b19_runtime;
#[path = "tests/condition_atoms_batch19_runtime.rs"]
mod condition_atoms_batch19_runtime;
#[path = "tests/condition_referenced_object_predicates_runtime.rs"]
mod condition_referenced_object_predicates_runtime;
#[path = "tests/event_slot_tails_b22_runtime.rs"]
mod event_slot_tails_b22_runtime;
#[path = "tests/numeric_genitive_that_many_b20_runtime.rs"]
mod numeric_genitive_that_many_b20_runtime;
#[path = "tests/object_query_atoms_and_sets_batch24_runtime.rs"]
mod object_query_atoms_and_sets_batch24_runtime;
#[path = "tests/postnominal_operand_continuation_b21_runtime.rs"]
mod postnominal_operand_continuation_b21_runtime;
#[path = "tests/review_followups_b22_runtime.rs"]
mod review_followups_b22_runtime;
#[path = "tests/review_followups_b23_runtime.rs"]
mod review_followups_b23_runtime;
#[path = "tests/speed_and_rule_markers_b20_runtime.rs"]
mod speed_and_rule_markers_b20_runtime;

#[path = "tests/keyword_rows_emdash_costs_b25_runtime.rs"]
mod keyword_rows_emdash_costs_b25_runtime;

#[path = "tests/review_followups_b25_runtime.rs"]
mod review_followups_b25_runtime;

#[path = "tests/library_knowledge_runtime.rs"]
mod library_knowledge_runtime;

#[path = "tests/review_followups_b26_runtime.rs"]
mod review_followups_b26_runtime;
#[path = "tests/unchosen_target_amounts_runtime.rs"]
mod unchosen_target_amounts_runtime;

#[path = "tests/casting_keyword_rows_b26_runtime.rs"]
mod casting_keyword_rows_b26_runtime;

#[path = "tests/event_slots_and_matchers_b27_runtime.rs"]
mod event_slots_and_matchers_b27_runtime;

#[path = "tests/batch_set_superlative_b29_runtime.rs"]
mod batch_set_superlative_b29_runtime;
#[path = "tests/coordinated_player_object_quality_grants_b29_runtime.rs"]
mod coordinated_player_object_quality_grants_b29_runtime;
#[path = "tests/destination_choice_b29_runtime.rs"]
mod destination_choice_b29_runtime;
#[path = "tests/draft_deck_cards_runtime.rs"]
mod draft_deck_cards_runtime;
#[path = "tests/fixed_set_cost_b29_runtime.rs"]
mod fixed_set_cost_b29_runtime;
#[path = "tests/legacy_residual_clusters_b28_runtime.rs"]
mod legacy_residual_clusters_b28_runtime;
#[path = "tests/player_count_target_bound_runtime.rs"]
mod player_count_target_bound_runtime;
#[path = "tests/pregame_opening_hand_b28_runtime.rs"]
mod pregame_opening_hand_b28_runtime;

#[path = "tests/trigger_ordering_runtime.rs"]
mod trigger_ordering_runtime;

#[path = "tests/day_night_runtime.rs"]
mod day_night_runtime;

#[path = "tests/batch3_lane_a_runtime.rs"]
mod batch3_lane_a_runtime;

#[path = "tests/site_card_primitives_b3_runtime.rs"]
mod site_card_primitives_b3_runtime;

#[path = "tests/site_card_primitives_runtime.rs"]
mod site_card_primitives_runtime;

#[path = "tests/as_transforms_runtime.rs"]
mod as_transforms_runtime;
#[path = "tests/caused_action_prohibition_runtime.rs"]
mod caused_action_prohibition_runtime;
#[path = "tests/command_zone_ninjutsu_runtime.rs"]
mod command_zone_ninjutsu_runtime;
#[path = "tests/fight_excess_damage_runtime.rs"]
mod fight_excess_damage_runtime;
#[path = "tests/ordinal_types_partitive_runtime.rs"]
mod ordinal_types_partitive_runtime;
#[path = "tests/prevention_follow_up_runtime.rs"]
mod prevention_follow_up_runtime;
#[path = "tests/static_permissions_batch48_runtime.rs"]
mod static_permissions_batch48_runtime;

#[path = "tests/batch3_lane_b_runtime.rs"]
mod batch3_lane_b_runtime;

#[path = "tests/batch3_lane_b_chosen_and_enchanted_players_runtime.rs"]
mod batch3_lane_b_chosen_and_enchanted_players_runtime;

#[path = "tests/batch3_objects_and_zones_runtime.rs"]
mod batch3_objects_and_zones_runtime;

#[path = "tests/caused_and_paid_event_triggers_runtime.rs"]
mod caused_and_paid_event_triggers_runtime;
#[path = "tests/earlier_object_anaphora_runtime.rs"]
mod earlier_object_anaphora_runtime;

#[path = "tests/counted_statics_and_cost_changes_runtime.rs"]
mod counted_statics_and_cost_changes_runtime;

#[path = "tests/entry_choices_and_copy_exceptions_runtime.rs"]
mod entry_choices_and_copy_exceptions_runtime;
#[path = "tests/lot1c_choices_and_casts_runtime.rs"]
mod lot1c_choices_and_casts_runtime;
#[path = "tests/lot1c_costs_and_colors_runtime.rs"]
mod lot1c_costs_and_colors_runtime;
#[path = "tests/lot1c_counts_and_graveyards_runtime.rs"]
mod lot1c_counts_and_graveyards_runtime;
#[path = "tests/lot1c_linked_exile_permissions_runtime.rs"]
mod lot1c_linked_exile_permissions_runtime;
#[path = "tests/lot1c_other_players_and_wands_runtime.rs"]
mod lot1c_other_players_and_wands_runtime;
#[path = "tests/lot1c_owned_entries_and_exhaust_runtime.rs"]
mod lot1c_owned_entries_and_exhaust_runtime;
#[path = "tests/lot1c_play_support.rs"]
mod lot1c_play_support;
#[path = "tests/lot1c_spell_limits_and_chosen_types_runtime.rs"]
mod lot1c_spell_limits_and_chosen_types_runtime;

#[path = "tests/alternative_activation_costs_runtime.rs"]
mod alternative_activation_costs_runtime;
#[path = "tests/alternative_stat_change_runtime.rs"]
mod alternative_stat_change_runtime;
#[path = "tests/counter_kinds_runtime.rs"]
mod counter_kinds_runtime;
#[path = "tests/distinct_mode_players_runtime.rs"]
mod distinct_mode_players_runtime;
#[path = "tests/equip_cost_runtime.rs"]
mod equip_cost_runtime;
#[path = "tests/granted_mana_holders_runtime.rs"]
mod granted_mana_holders_runtime;
#[path = "tests/mana_provenance_runtime.rs"]
mod mana_provenance_runtime;
#[path = "tests/minimal_payment_runtime.rs"]
mod minimal_payment_runtime;
#[path = "tests/off_timing_cast_runtime.rs"]
mod off_timing_cast_runtime;
#[path = "tests/offered_unless_payment_runtime.rs"]
mod offered_unless_payment_runtime;
#[path = "tests/own_condition_triggers_runtime.rs"]
mod own_condition_triggers_runtime;
#[path = "tests/owned_exile_count_runtime.rs"]
mod owned_exile_count_runtime;
#[path = "tests/parsed_card_support.rs"]
mod parsed_card_support;
#[path = "tests/pay_by_hand_runtime.rs"]
mod pay_by_hand_runtime;
#[path = "tests/prevention_rider_runtime.rs"]
mod prevention_rider_runtime;
#[path = "tests/repeated_loop_choices_runtime.rs"]
mod repeated_loop_choices_runtime;
#[path = "tests/tapped_others_payment_runtime.rs"]
mod tapped_others_payment_runtime;
#[path = "tests/tribute_and_enlist_runtime.rs"]
mod tribute_and_enlist_runtime;
