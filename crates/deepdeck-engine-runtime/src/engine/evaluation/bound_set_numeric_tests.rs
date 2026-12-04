//! Numeric readers over a bound object set and a restricted player
//! population: `the greatest power among those creatures` after a batch
//! attack trigger, `the number of players being attacked`.

use super::super::super::*;

fn definition(id: &str, type_line: &str, power: Option<i32>) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{1}".to_string(),
        power: power.map(|power| power.to_string()),
        toughness: power.map(|_| "1".to_string()),
        rules: Vec::new(),
    }
}

fn engine(players: usize) -> GameEngine {
    let filler = definition("filler", "Basic Land - Plains", None);
    GameEngine::new(
        GameSetup {
            players: (0..players)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 7,
            starting_player: 0,
        },
        2121,
    )
    .expect("bound set numeric test setup is valid")
}

fn creature(engine: &mut GameEngine, player: usize, id: &str, power: i32) {
    let owner = engine.state.players[player].id.clone();
    let mut card = card_instance(&owner, &definition(id, "Creature - Bear", Some(power)), 0);
    card.instance_id = id.to_string();
    engine.state.players[player].battlefield.push(card);
}

fn stack_object(decisions: BTreeMap<String, Value>) -> StackObject {
    StackObject {
        id: "stack:bound-set".to_string(),
        controller: "player-0".to_string(),
        card: card_instance(
            "player-0",
            &definition("trigger-source", "Creature - Treefolk", Some(5)),
            0,
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions,
        targets: BTreeMap::new(),
    }
}

/// `the greatest power among those creatures` (CR 608.2c): only the objects
/// the batch event recorded are members; a larger creature outside the set
/// is not read, and an empty record is zero.
#[test]
fn an_aggregate_over_the_recorded_event_set_reads_only_its_members() {
    let mut engine = engine(2);
    creature(&mut engine, 0, "attacker-a", 2);
    creature(&mut engine, 0, "attacker-b", 4);
    creature(&mut engine, 0, "home-guard", 9);
    let aggregate = json!({
        "kind": "aggregateObjects",
        "function": "greatest",
        "property": "power",
        "objects": { "kind": "decisionResult", "decisionId": "triggeringPermanentIds" },
    });
    assert_eq!(
        super::super::super::numeric_aggregate::aggregate_objects_supported(&aggregate),
        Some(true)
    );
    let decisions = BTreeMap::from([(
        "triggeringPermanentIds".to_string(),
        json!(["attacker-a", "attacker-b"]),
    )]);
    let stack = stack_object(decisions.clone());
    assert_eq!(
        engine.runtime_numeric_aggregate(&aggregate, &stack, &BTreeMap::new(), &decisions),
        Some(Some(4))
    );
    let empty = BTreeMap::from([("triggeringPermanentIds".to_string(), json!([]))]);
    assert_eq!(
        engine.runtime_numeric_aggregate(
            &aggregate,
            &stack_object(empty.clone()),
            &BTreeMap::new(),
            &empty
        ),
        Some(Some(0))
    );
}

/// `the number of players being attacked` (CR 506.2, 508.1b): the member is
/// the reference player of the population restriction, so the shared combat
/// fact counts each defending player once, however many creatures attack it.
#[test]
fn players_being_attacked_count_each_defending_player_once() {
    let mut engine = engine(3);
    creature(&mut engine, 0, "attacker-a", 2);
    creature(&mut engine, 0, "attacker-b", 3);
    for (attacker, defender) in [("attacker-a", "player-1"), ("attacker-b", "player-1")] {
        engine.state.combat.attackers.push(DeclaredAttacker {
            attacker_id: attacker.to_string(),
            defender: TargetRef::Player {
                player_id: defender.to_string(),
            },
            defending_player_id: defender.to_string(),
        });
    }
    let count = json!({
        "kind": "countPlayers",
        "players": {
            "kind": "filterPlayers",
            "players": { "kind": "eachPlayer" },
            "where": { "kind": "controllerIsBeingAttacked" },
        },
    });
    assert_eq!(engine.numeric_expression(&count, "player-0"), Some(1));
    engine.state.combat.attackers.clear();
    assert_eq!(engine.numeric_expression(&count, "player-0"), Some(0));
}
