//! Runtime proofs of the antecedent producers batch 14 adds (CR 118.3,
//! 603.12, 608.2c, 608.2h): the object a resolution cost paid with is bound
//! with its last known information, and a declared card target outside the
//! battlefield answers its printed power and toughness.
use super::*;

const PAID: &str = "resolutionCostPaidObject";

fn definition(id: &str, type_line: &str, power: &str, toughness: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{2}{B}".to_string(),
        power: Some(power.to_string()),
        toughness: Some(toughness.to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant", "0", "0"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        1414,
    )
    .expect("paid-object runtime test setup is valid")
}

fn power_of(binding: &str) -> Value {
    json!({"kind": "powerOf", "object": {"kind": "singleBoundObject", "binding": binding}})
}

fn stack_object(engine: &GameEngine) -> StackObject {
    StackObject {
        id: "stack-source".to_string(),
        controller: "player-0".to_string(),
        card: engine.state.players[0].library[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// `you may sacrifice another creature. When you do, ... that creature's
/// power`: the sacrificed creature's last known power, its pump included,
/// not the printed power of the card it became (CR 400.7, 608.2h).
#[test]
fn a_sacrificed_cost_creature_is_bound_with_its_last_known_power() {
    let mut engine = engine();
    let mut creature = card_instance(
        "player-0",
        &definition("fodder", "Creature — Goblin", "2", "2"),
        0,
    );
    creature.instance_id = "fodder".to_string();
    creature.power_modifier = 3;
    engine.state.players[0].battlefield.push(creature);
    let snapshot = engine.resolution_cost_paid_snapshot("player-0");
    // The payment sacrifices it (CR 701.21a).
    let mut sacrificed = engine.state.players[0].battlefield.remove(0);
    reset_after_leaving_battlefield(&mut sacrificed);
    engine.state.players[0].graveyard.push(sacrificed);
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    engine.record_resolution_cost_paid_object(
        PAID,
        snapshot,
        "player-0",
        &mut bindings,
        &mut decisions,
    );
    assert!(matches!(
        bindings.get(PAID),
        Some(RuntimeBinding::Objects(objects)) if objects == &vec!["fodder".to_string()]
    ));
    assert_eq!(
        engine.bound_object_numeric_read(&power_of(PAID), &bindings, &decisions),
        Some(Some(5)),
        "the paid object's last known power includes its modifier",
    );
}

/// A payment that moved no object (mana, life) binds nothing: no reader is
/// silently given zero or another object.
#[test]
fn a_payment_that_moves_no_object_binds_nothing() {
    let mut engine = engine();
    let mut creature = card_instance(
        "player-0",
        &definition("bystander", "Creature — Goblin", "2", "2"),
        0,
    );
    creature.instance_id = "bystander".to_string();
    engine.state.players[0].battlefield.push(creature);
    let snapshot = engine.resolution_cost_paid_snapshot("player-0");
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    engine.record_resolution_cost_paid_object(
        PAID,
        snapshot,
        "player-0",
        &mut bindings,
        &mut decisions,
    );
    assert!(bindings.get(PAID).is_none());
    assert!(decisions.is_empty());
}

/// `Return target Elf card from your graveyard to your hand. You gain life
/// equal to that card's power.`: the declared card, now in its owner's
/// hand, answers its printed power; a player target answers nothing.
#[test]
fn a_card_target_outside_the_battlefield_reads_its_printed_power() {
    let mut engine = engine();
    let mut card = card_instance(
        "player-0",
        &definition("returned-elf", "Creature — Elf", "4", "1"),
        0,
    );
    card.instance_id = "returned-elf".to_string();
    engine.state.players[0].hand.push(card);
    let mut source = stack_object(&engine);
    source.targets.insert(
        "targetCard".to_string(),
        TargetRef::Card {
            instance_id: "returned-elf".to_string(),
        },
    );
    source.targets.insert(
        "targetPlayer".to_string(),
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    );
    let bindings = BTreeMap::new();
    let power = json!({"kind": "powerOf", "object": {"kind": "chosenTarget", "id": "targetCard"}});
    let toughness =
        json!({"kind": "toughnessOf", "object": {"kind": "chosenTarget", "id": "targetCard"}});
    assert_eq!(
        engine.card_reference_printed_stat(&power, &source, &bindings),
        Some(4)
    );
    assert_eq!(
        engine.card_reference_printed_stat(&toughness, &source, &bindings),
        Some(1)
    );
    let player =
        json!({"kind": "powerOf", "object": {"kind": "chosenTarget", "id": "targetPlayer"}});
    assert_eq!(
        engine.card_reference_printed_stat(&player, &source, &bindings),
        None
    );
}

/// `you may blight 1. If you do, ... the blighted creature`: the payment
/// moves nothing, so the one creature whose -1/-1 counters increased is the
/// paid object (CR 701.65a); a bystander is never bound.
#[test]
fn a_blight_payment_binds_the_creature_that_received_the_counters() {
    let mut engine = engine();
    for id in ["blighted", "bystander"] {
        let mut creature = card_instance(
            "player-0",
            &definition(id, "Creature — Goblin", "3", "3"),
            0,
        );
        creature.instance_id = id.to_string();
        engine.state.players[0].battlefield.push(creature);
    }
    engine.state.players[0].battlefield[1]
        .counters
        .insert("-1/-1".to_string(), 1);
    let snapshot = engine.resolution_cost_paid_snapshot("player-0");
    // The payment puts one -1/-1 counter on the first creature.
    *engine.state.players[0].battlefield[0]
        .counters
        .entry("-1/-1".to_string())
        .or_insert(0) += 1;
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    engine.record_resolution_cost_paid_object(
        PAID,
        snapshot,
        "player-0",
        &mut bindings,
        &mut decisions,
    );
    assert!(matches!(
        bindings.get(PAID),
        Some(RuntimeBinding::Objects(objects)) if objects == &vec!["blighted".to_string()]
    ));
}
