//! Runtime proofs of the sacrifice of a permanent whose spell was cast when a
//! sorcery couldn't have been (CR 307.1, 514.3a, 603.7).
use super::parsed_card_support::{Wanted, parsed_rules, permanent};
use super::*;

const PARAPET: &str = "You may cast this spell as though it had flash. If you cast it any time a sorcery couldn't have been cast, the controller of the permanent it becomes sacrifices it at the beginning of the next cleanup step.\nCreatures you control get +0/+1.";

/// Parapet on the battlefield, its spell cast on or off sorcery timing.
fn parapet(off_timing: bool) -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("parapet", "Enchantment");
    definition.rules = parsed_rules("Parapet", "Enchantment", "{1}{W}", PARAPET);
    let mut card = test_instance("parapet", definition, "player-0");
    if off_timing {
        card.flags.insert(
            off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG.to_string(),
            true,
        );
    }
    engine.state.players[0].battlefield.push(card);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for player in &mut engine.state.players {
        player.hand.clear();
    }
    let entered = permanent(&engine, "parapet").expect("it entered").clone();
    engine.install_off_timing_sacrifice(&entered);
    engine
}

#[test]
fn a_permanent_cast_off_sorcery_timing_is_sacrificed_at_the_next_cleanup() {
    let mut engine = parapet(true);
    engine
        .run_cleanup_steps(&mut PassPriority)
        .expect("the cleanup steps run");
    assert!(permanent(&engine, "parapet").is_none());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "parapet")
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn a_permanent_cast_at_sorcery_timing_stays() {
    let mut engine = parapet(false);
    engine
        .run_cleanup_steps(&mut PassPriority)
        .expect("the cleanup steps run");
    assert!(permanent(&engine, "parapet").is_some());
}

#[test]
fn its_controller_at_that_time_sacrifices_it() {
    let mut engine = parapet(true);
    engine
        .change_permanent_controller("parapet", "player-1")
        .expect("control changes");
    engine
        .run_cleanup_steps(&mut PassPriority)
        .expect("the cleanup steps run");
    assert!(permanent(&engine, "parapet").is_none());
    // It goes to its owner's graveyard (CR 400.3).
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "parapet")
    );
}

#[test]
fn a_permanent_that_left_and_returned_is_another_object() {
    let mut engine = parapet(true);
    let mut card = engine.state.players[0].battlefield.remove(0);
    // The returned card is a new object (CR 400.7), cast by nobody.
    card.flags.clear();
    GameEngine::assign_tracked_zone_identity(&mut card, "returned-parapet");
    engine.state.players[0].battlefield.push(card);
    engine
        .run_cleanup_steps(&mut PassPriority)
        .expect("the cleanup steps run");
    assert!(permanent(&engine, "parapet").is_some());
}

#[test]
fn sorcery_timing_is_the_active_main_phase_with_an_empty_stack() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    assert!(engine.sorcery_could_be_cast("player-0"));
    assert!(!engine.sorcery_could_be_cast("player-1"));
    engine.state.step = GameStep::EndStep;
    assert!(!engine.sorcery_could_be_cast("player-0"));
}

#[test]
fn a_spell_copy_keeps_no_off_timing_record() {
    let mut flags = BTreeMap::from([(
        off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG.to_string(),
        true,
    )]);
    cast_events::mark_spell_copy(&mut flags);
    assert!(!flags.contains_key(off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG));
}

/// Passes whenever passing is offered.
struct PassPriority;

impl DecisionProvider for PassPriority {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        match request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::PassPriority)
        {
            Some(index) => Ok(index),
            None => Wanted::default().choose(state, request),
        }
    }
}
