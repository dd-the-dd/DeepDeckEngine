//! CR 303.4a / 115.1c / 704.5m: an Aura whose enchant restriction names a
//! card in a graveyard (`Enchant creature card in an opponent's graveyard`)
//! targets that card as it is cast, stays attached to it on the battlefield
//! while the card still matches in that zone, and is put into its owner's
//! graveyard once the card leaves the zone.
use super::*;

fn graveyard_aura() -> CardInstance {
    let mut definition = test_definition("aura", "Enchantment - Aura");
    definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "enchant",
            "zone": { "kind": "anyGraveyard" },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "owner": {
                "kind": "opponentsOf",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } }
            }
        }
    }));
    test_instance("aura", definition, "player-0")
}

/// The Aura spell as cast: its declared card target carries the incarnation
/// captured at declaration (CR 400.7), as the casting path records it.
fn aura_stack_object(engine: &GameEngine, card: CardInstance, target: &TargetRef) -> StackObject {
    let mut decisions = BTreeMap::new();
    engine
        .capture_target_incarnation(&mut decisions, "enchantTarget", target)
        .expect("capture the declared card target");
    StackObject {
        id: "stack:aura".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions,
        targets: BTreeMap::from([("enchantTarget".to_string(), target.clone())]),
    }
}

fn admitted(engine: &mut GameEngine, mut card: CardInstance) -> CardInstance {
    engine
        .assign_new_object_incarnation(&mut card)
        .expect("admit test object");
    card
}

#[test]
fn graveyard_aura_targets_only_a_matching_card_an_opponent_owns() {
    let mut engine = test_engine(2);
    let theirs = test_instance(
        "their-bear",
        test_definition("their-bear", "Creature - Bear"),
        "player-1",
    );
    let theirs = admitted(&mut engine, theirs);
    engine.state.players[1].graveyard.push(theirs);
    let their_land = test_instance(
        "their-land",
        test_definition("their-land", "Land"),
        "player-1",
    );
    let their_land = admitted(&mut engine, their_land);
    engine.state.players[1].graveyard.push(their_land);
    let mine = test_instance(
        "my-bear",
        test_definition("my-bear", "Creature - Bear"),
        "player-0",
    );
    let mine = admitted(&mut engine, mine);
    engine.state.players[0].graveyard.push(mine);
    let card_target = |id: &str| TargetRef::Card {
        instance_id: id.to_string(),
    };
    for (id, legal) in [
        ("their-bear", true),
        ("their-land", false),
        ("my-bear", false),
    ] {
        let target = card_target(id);
        let stack_object = aura_stack_object(&engine, graveyard_aura(), &target);
        assert_eq!(
            engine.target_is_legal_for_stack_object("enchantTarget", &target, &stack_object),
            legal,
            "{id}"
        );
    }
    // The target card leaves the graveyard in response (CR 608.2b).
    let target = card_target("their-bear");
    let stack_object = aura_stack_object(&engine, graveyard_aura(), &target);
    let card = engine.state.players[1].graveyard.remove(0);
    engine.state.players[1].exile.push(card);
    assert!(!engine.target_is_legal_for_stack_object("enchantTarget", &target, &stack_object));
}

#[test]
fn aura_attached_to_a_graveyard_card_survives_sba_until_the_card_leaves() {
    let mut engine = test_engine(2);
    let host = test_instance(
        "their-bear",
        test_definition("their-bear", "Creature - Bear"),
        "player-1",
    );
    let host = admitted(&mut engine, host);
    engine.state.players[1].graveyard.push(host);
    let mut aura = graveyard_aura();
    aura.attached_to = Some("their-bear".to_string());
    let aura = admitted(&mut engine, aura);
    engine.state.players[0].battlefield.push(aura);
    engine
        .check_state_based_actions_with_provider(None)
        .expect("state-based actions run");
    assert_eq!(engine.state.players[0].battlefield.len(), 1);
    // The enchanted card is exiled: the Aura is attached to nothing legal.
    let card = engine.state.players[1].graveyard.remove(0);
    engine.state.players[1].exile.push(card);
    engine
        .check_state_based_actions_with_provider(None)
        .expect("state-based actions run");
    assert!(engine.state.players[0].battlefield.is_empty());
    assert_eq!(engine.state.players[0].graveyard.len(), 1);
}
