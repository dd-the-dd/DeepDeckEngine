//! Runtime proofs of a token put onto the battlefield blocking an attacking
//! creature (CR 506.3e, 509.1h): Brimaz's and Flash Foliage's tokens block the
//! attacker only when it attacks the token's controller, and are never
//! declared as blockers.
use super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: "{1}{W}".to_string(),
        name: id.to_string(),
        power: Some("2".to_string()),
        rules: Vec::new(),
        toughness: Some("2".to_string()),
        type_line: type_line.to_string(),
    }
}

fn engine() -> GameEngine {
    let mut filler = definition("blocking-filler", "Basic Land - Plains");
    filler.power = None;
    filler.toughness = None;
    GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: (0..3)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 1,
        },
        5063,
    )
    .expect("blocking test setup is valid")
}

fn add(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) {
    let owner = format!("player-{player}");
    let mut card = card_instance(&owner, &definition(id, type_line), 0);
    card.instance_id = id.to_string();
    engine.state.players[player].battlefield.push(card);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn attack(engine: &mut GameEngine, attacker: &str, defending_player: &str) {
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: attacker.to_string(),
        defender: TargetRef::Player {
            player_id: defending_player.to_string(),
        },
        defending_player_id: defending_player.to_string(),
    });
}

fn blocking_token_effect() -> Value {
    json!({
        "kind": "createTokens",
        "quantity": { "kind": "integer", "value": 1 },
        "blockingAttacker": { "kind": "chosenTarget", "id": "targetPermanent1" },
        "token": {
            "types": ["Creature"],
            "subtypes": ["Cat", "Soldier"],
            "colors": ["White"],
            "power": { "kind": "integer", "value": 1 },
            "toughness": { "kind": "integer", "value": 1 },
        },
    })
}

fn stack_targeting(engine: &GameEngine, source: &str, attacker: &str) -> StackObject {
    let (player, index) = engine.permanent_position(source).expect("source exists");
    let card = engine.state.players[player].battlefield[index].clone();
    let mut targets = BTreeMap::new();
    targets.insert(
        "targetPermanent1".to_string(),
        TargetRef::Permanent {
            instance_id: attacker.to_string(),
        },
    );
    StackObject {
        id: format!("stack:{source}"),
        controller: card.controller.clone(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets,
    }
}

#[test]
fn a_token_enters_blocking_the_creature_attacking_its_controller() {
    let mut engine = engine();
    add(&mut engine, 0, "brimaz", "Legendary Creature - Cat Soldier");
    add(&mut engine, 1, "attacker", "Creature - Bear");
    attack(&mut engine, "attacker", "player-0");
    let stack = stack_targeting(&engine, "brimaz", "attacker");
    let created = engine
        .create_tokens(
            &blocking_token_effect(),
            &stack,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .expect("the blocking token is created");
    let [token] = created.as_slice() else {
        panic!("one token is created: {created:?}");
    };
    let (player, index) = engine.permanent_position(token).expect("token exists");
    assert_eq!(
        engine.state.players[player].battlefield[index]
            .flags
            .get("blocking"),
        Some(&true)
    );
    assert!(
        engine
            .state
            .combat
            .blockers
            .iter()
            .any(|block| block.attacker_id == "attacker" && &block.blocker_id == token),
        "the attacker is blocked by the token"
    );
}

#[test]
fn a_token_never_blocks_a_creature_attacking_another_player() {
    let mut engine = engine();
    add(&mut engine, 0, "foliage", "Instant");
    add(&mut engine, 1, "attacker", "Creature - Bear");
    attack(&mut engine, "attacker", "player-2");
    let stack = stack_targeting(&engine, "foliage", "attacker");
    let created = engine
        .create_tokens(
            &blocking_token_effect(),
            &stack,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .expect("the token is still created");
    assert_eq!(created.len(), 1);
    assert!(engine.state.combat.blockers.is_empty());
    let (player, index) = engine
        .permanent_position(&created[0])
        .expect("token exists");
    assert_eq!(
        engine.state.players[player].battlefield[index]
            .flags
            .get("blocking"),
        None
    );
}
