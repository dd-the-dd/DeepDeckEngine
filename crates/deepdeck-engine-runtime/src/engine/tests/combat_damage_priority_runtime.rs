//! Priority in the combat damage step (CR 510.3): once the damage is dealt,
//! the abilities it triggered go on the stack and the players receive
//! priority, before the end of combat and the postcombat main phase. A combat
//! with first strike has two such steps (CR 510.4).
use super::*;

const GAINS_LIFE: &str = "Whenever this creature deals combat damage to a player, you gain 2 life.";

fn parsed_rules(text: &str) -> Vec<Value> {
    if text.is_empty() {
        return Vec::new();
    }
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Test Raider".to_string(),
        type_line: "Creature - Spirit".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect()
}

/// A 3/4 raider with `text` faces a player without creatures; each player has
/// a land, so that a player who asks for every priority is asked.
fn raid(text: &str) -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("raider", "Creature - Spirit");
    definition.power = Some("3".to_string());
    definition.toughness = Some("4".to_string());
    definition.rules = parsed_rules(text);
    let mut raider = test_instance("raider", definition, "player-0");
    raider.summoning_sick = false;
    let land = |owner: &str| {
        test_instance(
            &format!("land-{owner}"),
            test_definition("land", "Basic Land - Plains"),
            owner,
        )
    };
    engine.state.players[0].battlefield = vec![raider, land("player-0")];
    engine.state.players[1].battlefield = vec![land("player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Attacks with everything, passes every priority, and keeps who was asked in
/// the combat damage step, with both life totals and the stack size.
struct RaidAndPass {
    explicit_pass: bool,
    asked: Vec<(String, i32, i32, usize)>,
}

impl RaidAndPass {
    fn new(explicit_pass: bool) -> Self {
        Self {
            explicit_pass,
            asked: Vec::new(),
        }
    }
}

impl DecisionProvider for RaidAndPass {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let position = |kind: ActionKind| {
            request
                .options
                .iter()
                .position(|action| action.kind == kind)
        };
        match request.kind {
            DecisionKind::Attackers => {
                position(ActionKind::DeclareAttacker).or(position(ActionKind::FinishAttackers))
            }
            DecisionKind::Priority => {
                if state.step == GameStep::CombatDamage {
                    self.asked.push((
                        request.player_id.clone(),
                        state.players[0].life,
                        state.players[1].life,
                        state.stack.len(),
                    ));
                }
                position(ActionKind::PassPriority)
            }
            _ => Some(0),
        }
        .ok_or_else(|| EngineError::new("scripted combat action is unavailable"))
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        self.explicit_pass
    }
}

fn asked(expected: &[(&str, i32, i32, usize)]) -> Vec<(String, i32, i32, usize)> {
    expected
        .iter()
        .map(|(player, mine, theirs, stack)| (player.to_string(), *mine, *theirs, *stack))
        .collect()
}

#[test]
fn both_players_receive_priority_after_combat_damage() {
    let mut engine = raid("");
    let mut provider = RaidAndPass::new(true);
    engine.run_combat(&mut provider).expect("combat completes");
    assert_eq!(
        provider.asked,
        asked(&[("player-0", 20, 17, 0), ("player-1", 20, 17, 0)])
    );
}

#[test]
fn nobody_is_asked_after_combat_damage_when_nobody_can_act() {
    let mut engine = raid(GAINS_LIFE);
    let mut provider = RaidAndPass::new(false);
    engine.run_combat(&mut provider).expect("combat completes");
    assert!(provider.asked.is_empty());
    assert_eq!(engine.state.players[1].life, 17);
}

#[test]
fn an_ability_triggered_by_combat_damage_resolves_in_the_combat_damage_step() {
    let mut engine = raid(GAINS_LIFE);
    let mut provider = RaidAndPass::new(true);
    engine.run_combat(&mut provider).expect("combat completes");
    assert_eq!(
        provider.asked,
        asked(&[
            ("player-0", 20, 17, 1),
            ("player-1", 20, 17, 1),
            ("player-0", 22, 17, 0),
            ("player-1", 22, 17, 0),
        ])
    );
    assert!(engine.state.stack.is_empty());
    let resolved = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "triggeredAbilityResolved")
        .expect("the ability resolves");
    assert_eq!(resolved.step, GameStep::CombatDamage);
}

#[test]
fn each_combat_damage_step_of_a_double_striker_has_its_own_priority() {
    let mut engine = raid(&format!("Double strike\n{GAINS_LIFE}"));
    let mut provider = RaidAndPass::new(true);
    engine.run_combat(&mut provider).expect("combat completes");
    // The first trigger resolves before the second damage is dealt.
    assert_eq!(
        provider.asked,
        asked(&[
            ("player-0", 20, 17, 1),
            ("player-1", 20, 17, 1),
            ("player-0", 22, 17, 0),
            ("player-1", 22, 17, 0),
            ("player-0", 22, 14, 1),
            ("player-1", 22, 14, 1),
            ("player-0", 24, 14, 0),
            ("player-1", 24, 14, 0),
        ])
    );
}
