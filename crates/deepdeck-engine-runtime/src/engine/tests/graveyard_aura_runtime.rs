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

/// CR 303.4a / 607.2a: `Return enchanted creature card to the battlefield
/// under your control and attach this Aura to it.` as lowered: the card the
/// Aura enchants in an opponent's graveyard enters under the Aura
/// controller's control, the Aura is attached to the new permanent and the
/// Aura remembers it as its linked object.
#[test]
fn attached_card_returns_under_aura_controller_linked_and_reattached() {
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
    engine.state.players[0].battlefield.push(aura.clone());
    let stack_object = StackObject {
        id: "stack:aura-trigger".to_string(),
        controller: "player-0".to_string(),
        card: aura,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([
        {
            "kind": "moveCards",
            "cards": { "kind": "attachedObject", "attachment": { "kind": "self" } },
            "to": {
                "kind": "battlefield",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "tapped": false
            },
            "bind": "movedOntoBattlefield",
            "linkToSource": true
        },
        {
            "kind": "attachPermanent",
            "attachment": { "kind": "self" },
            "to": { "kind": "singleBoundObject", "binding": "movedOntoBattlefield" }
        },
    ]);
    let mut bindings = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut bindings,
            &mut decisions,
            &mut EmeritusDecisionProvider,
        )
        .expect("the lowered return-and-attach program executes");
    assert!(engine.state.players[1].graveyard.is_empty());
    let creature = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "their-bear")
        .expect("the enchanted card entered under the Aura controller's control");
    assert_eq!(creature.controller, "player-0");
    let aura = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == "aura")
        .expect("the Aura stays on the battlefield");
    assert_eq!(aura.attached_to.as_deref(), Some("their-bear"));
    let links = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| {
            modifier["kind"] == "linkedWithSource" && modifier["sourceCardInstanceId"] == "aura"
        })
        .map(|modifier| modifier["cardInstanceId"].clone())
        .collect::<Vec<_>>();
    assert_eq!(links, vec![json!("their-bear")]);
}

/// Step 2 executed as lowered, then the Aura leaves the battlefield: the
/// trigger's stack object keeps the Aura's card instance (CR 603.10a).
fn aura_left_after_return(engine: &mut GameEngine) -> StackObject {
    let host = test_instance(
        "their-bear",
        test_definition("their-bear", "Creature - Bear"),
        "player-1",
    );
    let host = admitted(engine, host);
    engine.state.players[1].graveyard.push(host);
    let mut aura = graveyard_aura();
    aura.attached_to = Some("their-bear".to_string());
    let aura = admitted(engine, aura);
    engine.state.players[0].battlefield.push(aura.clone());
    let mut stack_object = StackObject {
        id: "stack:aura-trigger".to_string(),
        controller: "player-0".to_string(),
        card: aura,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let effects = json!([
        {
            "kind": "moveCards",
            "cards": { "kind": "attachedObject", "attachment": { "kind": "self" } },
            "to": {
                "kind": "battlefield",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "tapped": false
            },
            "bind": "movedOntoBattlefield",
            "linkToSource": true
        },
        {
            "kind": "attachPermanent",
            "attachment": { "kind": "self" },
            "to": { "kind": "singleBoundObject", "binding": "movedOntoBattlefield" }
        },
    ]);
    engine
        .execute_effects(
            &effects,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the lowered return-and-attach program executes");
    let position = engine.state.players[0]
        .battlefield
        .iter()
        .position(|card| card.instance_id == "aura")
        .expect("the Aura is attached");
    let aura = engine.state.players[0].battlefield.remove(position);
    stack_object.card = aura.clone();
    engine.state.players[0].graveyard.push(aura);
    stack_object
}

/// `When this Aura leaves the battlefield, that creature's controller
/// sacrifices it.` as lowered (CR 607.2a, 701.21a).
fn run_linked_sacrifice(engine: &mut GameEngine, stack_object: &StackObject) {
    let linked = json!({ "kind": "linkedObject", "source": { "kind": "self" } });
    let effects = json!([{
        "kind": "sacrificePermanent",
        "permanent": linked,
        "player": { "kind": "controllerOf", "object": linked }
    }]);
    engine
        .execute_effects(
            &effects,
            stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the lowered leaves-the-battlefield program executes");
}

#[test]
fn linked_creature_is_sacrificed_by_its_controller_when_the_aura_leaves() {
    let mut engine = test_engine(2);
    let stack_object = aura_left_after_return(&mut engine);
    run_linked_sacrifice(&mut engine, &stack_object);
    assert!(
        engine.state.players[0].battlefield.is_empty(),
        "the linked creature is sacrificed"
    );
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "their-bear"),
        "the sacrificed creature goes to its owner's graveyard"
    );
}

#[test]
fn linked_sacrifice_does_nothing_once_the_creature_is_a_new_object() {
    // Gone: the creature already left the battlefield.
    let mut engine = test_engine(2);
    let stack_object = aura_left_after_return(&mut engine);
    let bear = engine.state.players[0].battlefield.remove(0);
    engine.state.players[1].graveyard.push(bear);
    run_linked_sacrifice(&mut engine, &stack_object);
    assert_eq!(engine.state.players[1].graveyard.len(), 1);
    // Returned: the same card back on the battlefield is a new object (CR 400.7).
    let mut engine = test_engine(2);
    let stack_object = aura_left_after_return(&mut engine);
    let bear = engine.state.players[0].battlefield.remove(0);
    let bear = admitted(&mut engine, bear);
    engine.state.players[0].battlefield.push(bear);
    run_linked_sacrifice(&mut engine, &stack_object);
    assert_eq!(
        engine.state.players[0].battlefield.len(),
        1,
        "a new object is not the linked creature"
    );
}
