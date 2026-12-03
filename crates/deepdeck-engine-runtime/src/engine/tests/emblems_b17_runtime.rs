//! Emblems and boons in the command zone (CR 114): the static rule of an
//! emblem keeps applying after the object that created it left, and a
//! counted boon leaves once its abilities triggered that many times.
use super::*;

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

/// `Creatures you control get +1/+1.` re-homed in the command zone.
fn command_zone_anthem() -> Value {
    json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "command" },
        },
        "modifiers": [{
            "kind": "modifyPowerToughness",
            "objects": {
                "kind": "permanents",
                "controller": controller(),
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            },
            "power": 1,
            "toughness": 1,
        }],
    })
}

/// `Whenever you gain life, draw a card.` re-homed in the command zone.
fn command_zone_life_gain_draw() -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "lifeGained", "player": controller() },
        "effects": [{ "kind": "drawCards", "player": controller(), "count": { "kind": "integer", "value": 1 } }],
        "triggerZone": "command",
    })
}

fn creator_stack(effects: &Value) -> StackObject {
    StackObject {
        id: "stack:emblem-creator".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "emblem-creator",
            test_definition("emblem-creator", "Legendary Planeswalker - Liliana"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "activatedAbility",
            "source": { "kind": "self" },
            "costs": [],
            "effects": effects,
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn resolve(engine: &mut GameEngine, effects: &Value) {
    let stack = creator_stack(effects);
    execute_effects_at_resolution_start(
        engine,
        effects,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the emblem is created");
}

fn emblem_count(engine: &GameEngine) -> usize {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("commandZoneEmblem"))
        .count()
}

#[test]
fn an_emblem_static_applies_after_its_creator_left() {
    let effects = json!([{
        "kind": "createEmblem",
        "player": controller(),
        "object": "emblem",
        "abilities": [command_zone_anthem()],
    }]);
    assert!(rule_is_executable(&json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": effects,
    })));
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "bear",
        test_definition("bear", "Creature - Bear"),
        "player-0",
    ));
    let base = GameEngine::effective_power_toughness(&engine.state)["bear"].current_power;
    resolve(&mut engine, &effects);
    assert_eq!(emblem_count(&engine), 1);
    // The creator is gone (it was never on the battlefield here); the
    // emblem's anthem still applies to its owner's creatures only.
    assert_eq!(
        GameEngine::effective_power_toughness(&engine.state)["bear"].current_power,
        base + 1
    );
    engine.state.players[1].battlefield.push(test_instance(
        "opposing-bear",
        test_definition("opposing-bear", "Creature - Bear"),
        "player-1",
    ));
    assert_eq!(
        GameEngine::effective_power_toughness(&engine.state)["opposing-bear"].current_power,
        base
    );
}

#[test]
fn a_one_time_boon_leaves_after_its_first_trigger() {
    let effects = json!([{
        "kind": "createEmblem",
        "player": controller(),
        "object": "boon",
        "uses": 1,
        "abilities": [command_zone_life_gain_draw()],
    }]);
    assert!(rule_is_executable(&json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": effects,
    })));
    let mut engine = test_engine(2);
    resolve(&mut engine, &effects);
    assert_eq!(emblem_count(&engine), 1);

    engine.publish_created_life_gained_triggers("player-0", 2);
    assert_eq!(engine.state.stack.len(), 1, "the boon triggered once");
    assert_eq!(emblem_count(&engine), 0, "the one-time boon is used up");

    engine.publish_created_life_gained_triggers("player-0", 2);
    assert_eq!(
        engine.state.stack.len(),
        1,
        "a used-up boon never triggers again"
    );
}

#[test]
fn an_emblem_trigger_keeps_triggering_and_ignores_other_players() {
    let effects = json!([{
        "kind": "createEmblem",
        "player": controller(),
        "object": "emblem",
        "abilities": [command_zone_life_gain_draw()],
    }]);
    let mut engine = test_engine(2);
    resolve(&mut engine, &effects);
    engine.publish_created_life_gained_triggers("player-1", 2);
    assert!(engine.state.stack.is_empty(), "another player's life gain");
    engine.publish_created_life_gained_triggers("player-0", 2);
    engine.publish_created_life_gained_triggers("player-0", 2);
    assert_eq!(engine.state.stack.len(), 2);
    assert_eq!(
        emblem_count(&engine),
        1,
        "an emblem stays for the rest of the game"
    );
}

#[test]
fn unsupported_emblem_shapes_are_refused_not_inert() {
    let activated = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "payMana", "mana": "{1}{B}" }],
        "effects": [{ "kind": "drawCards", "player": controller(), "count": { "kind": "integer", "value": 1 } }],
        "activationZone": "command",
    });
    let mut battlefield_anthem = command_zone_anthem();
    battlefield_anthem["activeWhile"]["zone"] = json!({ "kind": "battlefield" });
    for ability in [activated, battlefield_anthem] {
        assert!(!command_zone::emblems::create_emblem_supported(&json!({
            "kind": "createEmblem",
            "player": controller(),
            "object": "emblem",
            "abilities": [ability],
        })));
    }
    // A counted boon needs a trigger to use it up.
    assert!(!command_zone::emblems::create_emblem_supported(&json!({
        "kind": "createEmblem",
        "player": controller(),
        "object": "boon",
        "uses": 1,
        "abilities": [command_zone_anthem()],
    })));
}
