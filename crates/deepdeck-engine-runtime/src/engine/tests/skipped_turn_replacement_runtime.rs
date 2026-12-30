//! Runtime proof of a turn replaced as it would begin (CR 614.10), compiled
//! from Time Vault: its controller is asked while the source is tapped,
//! accepting passes the turn to the next player, and the source untaps as
//! the first thing of the turn actually taken (CR 614.10b).
use super::*;

const ORACLE: &str = "This artifact enters tapped.\nThis artifact doesn't untap during your untap step.\nIf you would begin your turn while this artifact is tapped, you may skip that turn instead. If you do, untap this artifact.\n{T}: Take an extra turn after this one.";

fn vault_definition() -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Time Vault".to_string(),
        type_line: "Artifact".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut definition = test_definition("time-vault", "Artifact");
    definition.name = "Time Vault".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("native ability emits a rule"))
        .collect();
    for rule in &definition.rules {
        assert!(rule_is_executable(rule), "{rule:#}");
    }
    definition
}

/// Answers every offered replacement the same way and counts the offers.
struct Offer {
    accept: bool,
    asked: Vec<String>,
}

impl Offer {
    fn new(accept: bool) -> Self {
        Self {
            accept,
            asked: Vec::new(),
        }
    }
}

impl DecisionProvider for Offer {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.asked.push(request.player_id.clone());
        request
            .options
            .iter()
            .position(|option| {
                option.decisions.get("optionalReplacement") == Some(&json!(self.accept))
            })
            .ok_or_else(|| EngineError::new("expected an offered replacement"))
    }
}

/// A game in player 1's turn, with a tapped Vault for each of `owners`.
fn engine_with_vaults(owners: &[usize]) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.active_player = 1;
    for owner in owners {
        let mut vault = test_instance(
            &format!("vault-{owner}"),
            vault_definition(),
            &format!("player-{owner}"),
        );
        vault.tapped = true;
        engine.state.players[*owner].battlefield.push(vault);
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn vault_is_tapped(engine: &GameEngine, owner: usize) -> bool {
    engine.state.players[owner].battlefield[0].tapped
}

#[test]
fn a_tapped_vault_untaps_for_the_turn_its_controller_skips() {
    let mut engine = engine_with_vaults(&[0]);
    let turn = engine.state.turn_number;
    let mut provider = Offer::new(true);
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(engine.state.active_player, 1, "the turn was skipped");
    assert_eq!(engine.state.turn_number, turn + 1);
    assert!(!vault_is_tapped(&engine, 0));
    assert_eq!(provider.asked, ["player-0"]);
    // Untapped, it offers nothing for the next turn.
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(engine.state.active_player, 0);
    assert_eq!(provider.asked.len(), 1);
}

#[test]
fn a_declined_skip_leaves_the_turn_and_the_tapped_vault() {
    let mut engine = engine_with_vaults(&[0]);
    engine.pass_to_next_turn(&mut Offer::new(false)).unwrap();
    assert_eq!(engine.state.active_player, 0);
    assert!(vault_is_tapped(&engine, 0));
}

#[test]
fn a_scheduled_skip_waits_when_the_vault_replaces_the_turn() {
    let mut engine = engine_with_vaults(&[0]);
    engine.schedule_skipped_turn_part("player-0", "turn", 1, false);
    let mut provider = Offer::new(true);
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(engine.state.active_player, 1);
    // The scheduled skip was not used: it takes the following turn.
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(engine.state.active_player, 1);
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(engine.state.active_player, 0);
}

#[test]
fn two_players_who_always_skip_do_not_pass_turns_forever() {
    // Each Vault stays tapped until a turn begins (CR 614.10b), so each
    // player is asked once; the repeated offer is not made (CR 732.5).
    let mut engine = engine_with_vaults(&[0, 1]);
    let mut provider = Offer::new(true);
    engine.pass_to_next_turn(&mut provider).unwrap();
    assert_eq!(provider.asked, ["player-0", "player-1"]);
    assert_eq!(engine.state.active_player, 0);
    assert!(!vault_is_tapped(&engine, 0) && !vault_is_tapped(&engine, 1));
}
