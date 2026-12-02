//! deepdeck-oracle-engine-contracts integration tests.
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test integration <file_stem>::` selects one former binary.

mod ability_loss_then_destroy;
mod alternative_additional_costs;
mod arcane_denial_fsm;
mod assassins_trophy;
mod atomic_zone_change_batch;
mod azorius_signet;
mod ba_sing_se;
mod barrowgoyf_fsm;
mod boros_charm_fsm;
mod card_structure_factory;
mod city_of_traitors;
mod compound_activated_zone_change_fsm;
mod cyclonic_rift_overload;
mod dismember_fsm;
mod disruptor_flute;
mod emeritus_of_ideation;
mod exile_then_life;
mod faerie_macabre;
mod fellwar_stone;
mod graveyard_destination_replacement;
mod heroic_intervention;
mod karakas;
mod kicked_damage_replacement;
mod linked_exile_copy;
mod local_damage_life_fsm;
mod local_effect_state_machine;
mod lotus_petal;
mod mana_choice_damage;
mod mana_value_counter_fsm;
mod natures_lore;
mod opponent_library_search_trigger;
mod owner_library_reveal_sequence;
mod parser_runtime_boundary;
mod path_to_exile;
mod plain_damage_fsm;
mod plan_counter_reflexive;
mod rampant_growth;
mod rest_in_peace;
mod rhythm_of_the_wild;
mod simple_counter_fsm;
mod soulstone_sanctuary;
mod spirebluff_canal_fsm;
mod starting_town;
mod stomping_ground;
mod sunbillow_verge;
mod sunburst;
mod swan_song;
mod thoughtseize;
mod torpor_orb;
mod transform_action;
mod triggered_equipment;
mod unmask;
mod urzas_saga;
mod voice_of_victory;
mod zone_change_search_fsm;
