//! Runtime proof of scoped and distributed damage shields (CR 615.1a): a
//! scope is tested when the damage would be dealt, a population fixes one
//! shield per member as the effect resolves, and a combat-only shield
//! leaves noncombat damage alone.
use super::*;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{0}".to_string(),
        power: type_line.contains("Creature").then(|| "2".to_string()),
        toughness: type_line.contains("Creature").then(|| "2".to_string()),
        rules: Vec::new(),
    }
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Basic Land - Plains");
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        1515,
    )
    .expect("scoped shield test setup is valid")
}

fn put_permanent(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) {
    let owner = format!("player-{player}");
    let mut instance = card_instance(&owner, &definition(id, type_line), 0);
    instance.instance_id = id.to_string();
    engine.state.players[player].battlefield.push(instance);
}

fn stack_object() -> StackObject {
    StackObject {
        id: "stack:fog".to_string(),
        controller: "player-0".to_string(),
        card: card_instance("player-0", &definition("fog", "Instant"), 0),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn creatures() -> Value {
    json!({ "kind": "cardTypeContains", "value": "Creature" })
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn install(engine: &mut GameEngine, effect: &Value) -> Vec<Value> {
    assert!(
        effect_supported(effect),
        "shield effect is executable: {effect}"
    );
    engine
        .install_scoped_damage_shields(effect, &stack_object(), &BTreeMap::new(), &BTreeMap::new())
        .expect("scoped shield installs");
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("damagePreventionShield"))
        .cloned()
        .collect()
}

fn permanent(id: &str) -> TargetRef {
    TargetRef::Permanent {
        instance_id: id.to_string(),
    }
}

#[test]
fn combat_scope_prevents_only_combat_damage_to_matching_permanents() {
    // `Prevent all combat damage that would be dealt to creatures you
    // control this turn.`
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    put_permanent(&mut engine, 1, "wolf", "Creature - Wolf");
    put_permanent(&mut engine, 0, "forest", "Basic Land - Forest");
    let effect = json!({
        "kind": "preventDamage",
        "amount": { "kind": "all" },
        "combatOnly": true,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "recipient": { "kind": "permanents", "where": creatures(), "controller": controller() },
    });
    let shields = install(&mut engine, &effect);
    assert_eq!(shields.len(), 1, "a scope is one shield");
    let shield = &shields[0];
    assert!(engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "wolf",
        None,
        true
    ));
    // Noncombat damage is left alone.
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "wolf",
        None,
        false
    ));
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("wolf"),
        "bear",
        None,
        true
    ));
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("forest"),
        "wolf",
        None,
        true
    ));
    let you = TargetRef::Player {
        player_id: "player-0".to_string(),
    };
    assert!(!engine.damage_prevention_shield_applies(shield, &you, "wolf", None, true));
    // The scope is tested as the damage would be dealt: a creature that
    // arrives later is protected.
    put_permanent(&mut engine, 0, "late-bear", "Creature - Bear");
    assert!(engine.damage_prevention_shield_applies(
        shield,
        &permanent("late-bear"),
        "wolf",
        None,
        true
    ));
}

#[test]
fn source_scope_prevents_damage_only_from_matching_sources() {
    // `Prevent all damage creatures your opponents control would deal this
    // turn.`
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    put_permanent(&mut engine, 1, "wolf", "Creature - Wolf");
    put_permanent(&mut engine, 1, "mountain", "Basic Land - Mountain");
    let effect = json!({
        "kind": "preventDamage",
        "amount": { "kind": "all" },
        "combatOnly": false,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "source": {
            "kind": "permanents",
            "where": creatures(),
            "controller": { "kind": "opponentsOf", "player": controller() },
        },
    });
    let shields = install(&mut engine, &effect);
    let shield = &shields[0];
    assert!(engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "wolf",
        None,
        false
    ));
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("wolf"),
        "bear",
        None,
        false
    ));
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "mountain",
        None,
        false
    ));
    // An unknown source is outside every scope.
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "ghost",
        None,
        false
    ));
}

#[test]
fn population_installs_one_counted_shield_per_member() {
    // `Prevent the next 1 damage that would be dealt to each creature you
    // control this turn.`
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    put_permanent(&mut engine, 0, "elk", "Creature - Elk");
    put_permanent(&mut engine, 1, "wolf", "Creature - Wolf");
    let effect = json!({
        "kind": "preventDamage",
        "amount": 1,
        "combatOnly": false,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "recipient": { "kind": "eachPermanent", "where": creatures(), "player": controller() },
    });
    let shields = install(&mut engine, &effect);
    let mut recipients = shields
        .iter()
        .map(|shield| {
            shield["recipient"]["permanentId"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect::<Vec<_>>();
    recipients.sort();
    assert_eq!(recipients, vec!["bear", "elk"]);
    assert!(shields.iter().all(|shield| shield["remaining"] == json!(1)));
    let ids = shields
        .iter()
        .map(|shield| shield["shieldId"].as_u64().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 2, "each member shield has its own id");
    // A creature that arrives later is not a member.
    put_permanent(&mut engine, 0, "late-bear", "Creature - Bear");
    assert!(
        !shields
            .iter()
            .any(|shield| engine.damage_prevention_shield_applies(
                shield,
                &permanent("late-bear"),
                "wolf",
                None,
                false
            ))
    );
}

#[test]
fn group_scope_admits_the_player_and_the_collection() {
    // `Prevent all damage that would be dealt to you and creatures you
    // control this turn.`
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    put_permanent(&mut engine, 1, "wolf", "Creature - Wolf");
    let effect = json!({
        "kind": "preventDamage",
        "amount": { "kind": "all" },
        "combatOnly": false,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "recipient": {
            "kind": "anyOf",
            "parties": [
                controller(),
                { "kind": "permanents", "where": creatures(), "controller": controller() },
            ],
        },
    });
    let shields = install(&mut engine, &effect);
    assert_eq!(shields.len(), 1);
    let shield = &shields[0];
    let you = TargetRef::Player {
        player_id: "player-0".to_string(),
    };
    let opponent = TargetRef::Player {
        player_id: "player-1".to_string(),
    };
    assert!(engine.damage_prevention_shield_applies(shield, &you, "wolf", None, false));
    assert!(engine.damage_prevention_shield_applies(
        shield,
        &permanent("bear"),
        "wolf",
        None,
        false
    ));
    assert!(!engine.damage_prevention_shield_applies(shield, &opponent, "bear", None, false));
    assert!(!engine.damage_prevention_shield_applies(
        shield,
        &permanent("wolf"),
        "bear",
        None,
        false
    ));
}

#[test]
fn scoped_and_divided_shield_validation_refuses_malformed_parties() {
    let base = |recipient: Value| {
        json!({
            "kind": "preventDamage",
            "amount": { "kind": "all" },
            "combatOnly": false,
            "duration": { "kind": "untilEndOfCurrentTurn" },
            "recipient": recipient,
        })
    };
    // A nested group is not a shield party.
    assert!(!effect_supported(&base(json!({
        "kind": "anyOf",
        "parties": [controller(), { "kind": "anyOf", "parties": [controller(), controller()] }],
    }))));
    // A redirection to a scope names no single new recipient (CR 614.9).
    let mut redirect = base(json!({ "kind": "permanents", "where": creatures() }));
    redirect["redirectTo"] = json!({ "kind": "permanents", "where": creatures() });
    assert!(!effect_supported(&redirect));
    // A division needs a counted amount and a declared recipient.
    let mut divided = base(json!({ "kind": "chosenTargets", "id": "target" }));
    divided["divisionDecisionId"] = json!("target:division");
    assert!(
        !effect_supported(&divided),
        "`all` damage cannot be divided"
    );
    divided["amount"] = json!(3);
    assert!(effect_supported(&divided));
}

#[test]
fn divided_shield_gives_each_legal_target_its_announced_share() {
    // `Prevent the next 3 damage that would be dealt this turn to any
    // number of targets, divided as you choose.` with shares 2 and 1.
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    let mut stack = stack_object();
    stack.targets.insert(
        "target:0".to_string(),
        TargetRef::Player {
            player_id: "player-0".to_string(),
        },
    );
    stack
        .targets
        .insert("target:1".to_string(), permanent("bear"));
    let decisions = BTreeMap::from([
        ("target".to_string(), json!(["player-0", "bear"])),
        ("target:division".to_string(), json!([2, 1])),
    ]);
    let effect = json!({
        "kind": "preventDamage",
        "amount": 3,
        "combatOnly": false,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "recipient": { "kind": "chosenTargets", "id": "target" },
        "divisionDecisionId": "target:division",
    });
    let shields = engine
        .divided_prevention_shields(&effect, &stack, &decisions)
        .expect("one share per declared target");
    let parts = shields
        .iter()
        .map(|shield| (shield["recipient"]["id"].clone(), shield["amount"].clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        parts,
        vec![(json!("target:0"), json!(2)), (json!("target:1"), json!(1))]
    );
    assert!(
        shields
            .iter()
            .all(|shield| shield.get("divisionDecisionId").is_none())
    );
    // A share count that differs from the declared targets is an error.
    let short = BTreeMap::from([
        ("target".to_string(), json!(["player-0", "bear"])),
        ("target:division".to_string(), json!([3])),
    ]);
    assert!(
        engine
            .divided_prevention_shields(&effect, &stack, &short)
            .is_err()
    );
}

fn departed_source(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
) -> super::source_lki::ResolvedDamageSource {
    let index = engine.state.players[player]
        .battlefield
        .iter()
        .position(|card| card.instance_id == id)
        .expect("departing source is on the battlefield");
    let card = engine.state.players[player].battlefield.remove(index);
    let properties = engine.source_damage_properties(&card);
    engine.state.players[player].graveyard.push(card.clone());
    super::source_lki::ResolvedDamageSource {
        card,
        properties,
        last_known: true,
    }
}

#[test]
fn source_scope_reads_a_departed_source_as_it_last_existed() {
    // `Prevent all damage that would be dealt by creatures this turn.`, then
    // a creature deals damage after it left the battlefield (CR 608.2h, 609.7).
    let mut engine = engine();
    put_permanent(&mut engine, 0, "bear", "Creature - Bear");
    put_permanent(&mut engine, 1, "wolf", "Creature - Wolf");
    put_permanent(&mut engine, 1, "myr", "Artifact");
    let effect = json!({
        "kind": "preventDamage",
        "amount": { "kind": "all" },
        "combatOnly": false,
        "duration": { "kind": "untilEndOfCurrentTurn" },
        "source": { "kind": "permanents", "where": creatures() },
    });
    let shields = install(&mut engine, &effect);
    let shield = shields[0].clone();
    let wolf = departed_source(&mut engine, 1, "wolf");
    let myr = departed_source(&mut engine, 1, "myr");
    let bear = permanent("bear");
    // Without its last-known profile, a departed source is not guessed.
    assert!(!engine.damage_prevention_shield_applies(&shield, &bear, "wolf", None, false));
    assert!(engine.damage_prevention_shield_applies(&shield, &bear, "wolf", Some(&wolf), false));
    // A noncreature source as it last existed stays outside the scope.
    assert!(!engine.damage_prevention_shield_applies(&shield, &bear, "myr", Some(&myr), false));
    // A profile of another object never stands in for the source.
    assert!(!engine.damage_prevention_shield_applies(&shield, &bear, "ghost", Some(&wolf), false));

    // A scoped redirection shield uses the same source matcher (CR 614.9).
    let mut redirection = shield;
    redirection["kind"] = json!("damageRedirectionShield");
    redirection["redirectTo"] = json!({ "playerId": "player-1" });
    engine.state.rule_modifiers.push(redirection);
    assert!(engine.damage_redirection_shield_applies(&bear, 2, "wolf", Some(&wolf), false));
    assert!(!engine.damage_redirection_shield_applies(&bear, 2, "wolf", None, false));
    assert!(!engine.damage_redirection_shield_applies(&bear, 2, "myr", Some(&myr), false));
}
