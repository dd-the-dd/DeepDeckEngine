//! Commander ninjutsu (CR 702.49d) compiled from real Oracle text: the same
//! activated ability from the hand and from the command zone.
use super::*;

const COMMANDER_NINJUTSU: &str = "Commander ninjutsu {U}{B} ({U}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand or the command zone tapped and attacking.)";
const NINJUTSU: &str = "Ninjutsu {U}{B} ({U}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)";

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn ninja(text: &str) -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Hidden Blade".to_string(),
        type_line: "Legendary Creature \u{2014} Human Ninja".to_string(),
        mana_cost: Some("{1}{U}{B}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let mut definition = test_definition("ninja", "Legendary Creature - Human Ninja");
    definition.mana_cost = "{1}{U}{B}".to_string();
    definition.is_commander = true;
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("every ability has a rule"))
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance("ninja", definition, "player-0")
}

/// A bear of player 0 attacks the second opponent, after blocks.
fn attack_engine() -> GameEngine {
    let mut engine = test_engine(3);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::DeclareBlockers;
    let mut bear = test_instance(
        "bear",
        test_definition("bear", "Creature - Bear"),
        "player-0",
    );
    bear.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield = vec![
        bear,
        mana_source("island", "Basic Land - Island", "{U}", None),
        mana_source("swamp", "Basic Land - Swamp", "{B}", None),
    ];
    engine.state.players[0].hand.clear();
    engine.state.combat.attackers = vec![DeclaredAttacker {
        attacker_id: "bear".to_string(),
        defender: TargetRef::Player {
            player_id: "player-2".to_string(),
        },
        defending_player_id: "player-2".to_string(),
    }];
    engine
}

fn activation(engine: &GameEngine) -> Option<LegalAction> {
    engine.legal_priority_actions(0).into_iter().find(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("ninja")
    })
}

fn attack_with_the_ninja(engine: &mut GameEngine) {
    let action = activation(engine).expect("commander ninjutsu is offered");
    engine
        .apply_priority_action(&action, &mut FirstOption)
        .expect("commander ninjutsu is activated");
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "bear"),
        "the unblocked attacker returned to hand as a cost"
    );
    engine
        .resolve_top_stack(&mut FirstOption)
        .expect("commander ninjutsu resolves");
    let (player, index) = engine
        .permanent_position("ninja")
        .expect("the ninja entered the battlefield");
    assert_eq!(player, 0);
    assert!(engine.state.players[player].battlefield[index].tapped);
    let attack = engine
        .state
        .combat
        .attackers
        .iter()
        .find(|attacker| attacker.attacker_id == "ninja")
        .expect("the ninja is attacking");
    assert_eq!(attack.defending_player_id, "player-2");
}

#[test]
fn commander_ninjutsu_attacks_from_the_command_zone() {
    let mut engine = attack_engine();
    engine.state.players[0].command_zone = vec![ninja(COMMANDER_NINJUTSU)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    attack_with_the_ninja(&mut engine);
    assert!(
        engine.state.players[0]
            .command_zone
            .iter()
            .all(|card| card.instance_id != "ninja"),
        "the card left the command zone"
    );
}

#[test]
fn commander_ninjutsu_attacks_from_the_hand() {
    let mut engine = attack_engine();
    engine.state.players[0].hand = vec![ninja(COMMANDER_NINJUTSU)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    attack_with_the_ninja(&mut engine);
}

#[test]
fn plain_ninjutsu_does_not_function_in_the_command_zone() {
    let mut engine = attack_engine();
    engine.state.players[0].command_zone = vec![ninja(NINJUTSU)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(activation(&engine).is_none());
}

#[test]
fn commander_ninjutsu_needs_an_unblocked_attacker_and_its_owner() {
    let mut engine = attack_engine();
    engine.state.players[0].command_zone = vec![ninja(COMMANDER_NINJUTSU)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    // Before blocks no attacker is unblocked (CR 509.1h).
    engine.state.step = GameStep::DeclareAttackers;
    assert!(activation(&engine).is_none());
    engine.state.step = GameStep::DeclareBlockers;
    assert!(activation(&engine).is_some());
    // An opponent never activates it.
    assert!(
        !engine
            .legal_priority_actions(1)
            .into_iter()
            .any(|action| { action.card_instance_id.as_deref() == Some("ninja") })
    );
}
