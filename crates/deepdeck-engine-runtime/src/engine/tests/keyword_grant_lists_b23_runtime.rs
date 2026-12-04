//! Runtime proofs of granted keyword-list items compiled from Oracle text
//! (batch 23): a landwalk over a typed land predicate (CR 702.14c), printed
//! and granted by a static ability, and an equip ability granted to
//! Equipment by a static ability (CR 702.6a, 613.1f), activated from the
//! granted layer.
use super::*;

fn compiled(id: &str, name: &str, type_line: &str, oracle_text: &str) -> CardDefinition {
    let creature = type_line.contains("Creature");
    let compilation = compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: creature.then(|| "2".to_string()),
        toughness: creature.then(|| "2".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{2}".to_string()),
            oracle_text: Some(oracle_text.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

fn creature(id: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Soldier");
    definition.power = Some("2".to_string());
    definition.toughness = Some("2".to_string());
    test_instance(id, definition, owner)
}

fn land(id: &str, type_line: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), "player-1")
}

fn attack(engine: &mut GameEngine, attacker: &str) {
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: attacker.to_string(),
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
}

fn permanent<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    let (player, index) = engine.permanent_position(id).expect("on the battlefield");
    &engine.state.players[player].battlefield[index]
}

fn can_block(engine: &GameEngine, blocker: &str, attacker: &str) -> bool {
    engine.can_block(permanent(engine, blocker), permanent(engine, attacker))
}

#[test]
fn printed_snow_swampwalk_reads_the_snow_and_subtype_of_the_defenders_lands() {
    let mut engine = test_engine(2);
    let legions = compiled(
        "legions",
        "Legions of Lim-D\u{fb}l",
        "Creature \u{2014} Zombie",
        "Snow swampwalk (This creature can't be blocked as long as defending player controls a snow Swamp.)",
    );
    engine.state.players[0].battlefield = vec![test_instance("legions", legions, "player-0")];
    engine.state.players[1].battlefield = vec![
        creature("blocker", "player-1"),
        land("swamp", "Basic Land \u{2014} Swamp"),
        land("snow-forest", "Basic Snow Land \u{2014} Forest"),
    ];
    attack(&mut engine, "legions");
    assert!(
        can_block(&engine, "blocker", "legions"),
        "a Swamp that isn't snow and a snow land that isn't a Swamp"
    );
    engine.state.players[1]
        .battlefield
        .push(land("snow-swamp", "Basic Snow Land \u{2014} Swamp"));
    assert!(
        !can_block(&engine, "blocker", "legions"),
        "CR 702.14c: the defending player controls a snow Swamp"
    );
}

#[test]
fn granted_nonbasic_landwalk_follows_the_equipment() {
    let mut engine = test_engine(2);
    let boots = compiled(
        "boots",
        "Trailblazer's Boots",
        "Artifact \u{2014} Equipment",
        "Equipped creature has nonbasic landwalk. (It can't be blocked as long as defending player controls a nonbasic land.)\nEquip {2}",
    );
    let mut boots = test_instance("boots", boots, "player-0");
    boots.attached_to = Some("walker".to_string());
    engine.state.players[0].battlefield = vec![creature("walker", "player-0"), boots];
    engine.state.players[1].battlefield = vec![
        creature("blocker", "player-1"),
        land("plains", "Basic Land \u{2014} Plains"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    attack(&mut engine, "walker");
    assert!(can_block(&engine, "blocker", "walker"), "only a basic land");
    engine.state.players[1]
        .battlefield
        .push(land("nonbasic", "Land"));
    assert!(
        !can_block(&engine, "blocker", "walker"),
        "the equipped creature has nonbasic landwalk"
    );
    engine.state.players[0].battlefield[1].attached_to = None;
    assert!(
        can_block(&engine, "blocker", "walker"),
        "an unequipped creature loses the granted keyword"
    );
}

#[test]
fn an_equip_ability_granted_by_a_static_ability_is_activated_and_attaches() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    let armorer = compiled(
        "armorer",
        "Granted Equip Probe",
        "Creature \u{2014} Human Artificer",
        "Equipment you control have equip {0}.",
    );
    // An Equipment with no printed equip ability: only the grant equips it.
    let mut sword = test_definition("sword", "Artifact \u{2014} Equipment");
    sword.rules.clear();
    engine.state.players[0].battlefield = vec![
        test_instance("armorer", armorer, "player-0"),
        test_instance("sword", sword, "player-0"),
        creature("bearer", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let equip = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some("sword")
                && action.decisions.contains_key("grantedEquipRule")
                && action.targets.values().any(|target| {
                    matches!(target, TargetRef::Permanent { instance_id } if instance_id == "bearer")
                })
        })
        .expect("the granted equip ability is a legal activation");
    engine
        .apply_priority_action(&equip, &mut EmeritusDecisionProvider)
        .expect("activate the granted equip ability");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("equip resolves");
    assert_eq!(
        permanent(&engine, "sword").attached_to.as_deref(),
        Some("bearer")
    );

    // Without the grantor the Equipment has no equip ability at all.
    engine.state.players[0]
        .battlefield
        .retain(|card| card.instance_id != "armorer");
    assert!(
        engine
            .legal_priority_actions(0)
            .iter()
            .all(|action| action.card_instance_id.as_deref() != Some("sword")),
        "the grant is gone with its source"
    );
}
