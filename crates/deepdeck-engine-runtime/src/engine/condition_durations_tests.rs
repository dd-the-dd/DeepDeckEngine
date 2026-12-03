//! Watched durations of resolved characteristic changes (CR 611.2b) and the
//! linked-exile owner as a performer (CR 607.2a, 108.3).
use super::*;

struct NoChoices;
impl DecisionProvider for NoChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new("watched durations need no choice"))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    serde_json::from_value(
        json!({"id":id,"name":id,"typeLine":type_line,"manaCost":"{1}","power":"2","toughness":"2"}),
    )
    .unwrap()
}

fn card(id: &str, type_line: &str, owner: &str) -> CardInstance {
    let mut result = card_instance(owner, &definition(id, type_line), 0);
    result.instance_id = id.to_string();
    result.controller = owner.to_string();
    result
}

/// Two players with libraries; the source on player 0's battlefield and the
/// affected permanent `target` on player 1's, declared as target `t`.
fn setup(target_type: &str) -> (GameEngine, StackObject) {
    let filler = definition("filler", "Basic Land \u{2014} Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player{index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        611,
    )
    .unwrap();
    let source = card("source", "Artifact", "player-0");
    let target = card("target", target_type, "player-1");
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[1].battlefield.push(target);
    let stack = StackObject {
        id: "stack:watched".into(),
        controller: "player-0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "t".into(),
            TargetRef::Permanent {
                instance_id: "target".into(),
            },
        )]),
    };
    (engine, stack)
}

fn run(engine: &mut GameEngine, stack: &StackObject, effects: Value) {
    engine
        .execute_effects(
            &effects,
            stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut NoChoices,
        )
        .unwrap();
}

fn target_markers(engine: &GameEngine, kind: &str) -> usize {
    let (player, index) = engine.permanent_position("target").unwrap();
    engine.state.players[player].battlefield[index]
        .definition
        .printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some(kind))
        .count()
}

fn set_counter(engine: &mut GameEngine, counter: &str, count: i32) {
    let (player, index) = engine.permanent_position("target").unwrap();
    engine.state.players[player].battlefield[index]
        .counters
        .insert(counter.to_string(), count);
}

fn swamp_while_mire() -> Value {
    json!([{
        "kind": "modifySubtypeSet",
        "object": {"kind": "chosenTarget", "id": "t"},
        "subtypeClass": "land",
        "mode": "replace",
        "subtypes": ["Swamp"],
        "duration": {"kind": "whileAffectedObjectHasCounter", "counter": "mire"},
    }])
}

/// `That land is a Swamp for as long as it has a mire counter on it`: the
/// change lasts while the counter stays, and ends at the next state check
/// after the last counter is removed, even if a counter comes back.
#[test]
fn a_counter_window_ends_when_the_affected_object_loses_its_last_counter() {
    let (mut engine, stack) = setup("Land");
    set_counter(&mut engine, "mire", 1);
    assert!(effect_supported(&swamp_while_mire()[0]));
    run(&mut engine, &stack, swamp_while_mire());
    assert_eq!(target_markers(&engine, "subtypeSetModification"), 1);

    engine.expire_watched_durations();
    assert_eq!(
        target_markers(&engine, "subtypeSetModification"),
        1,
        "the counter is still there"
    );

    set_counter(&mut engine, "mire", 0);
    engine.expire_watched_durations();
    assert_eq!(target_markers(&engine, "subtypeSetModification"), 0);

    set_counter(&mut engine, "mire", 1);
    engine.expire_watched_durations();
    assert_eq!(
        target_markers(&engine, "subtypeSetModification"),
        0,
        "an ended effect stays ended (CR 611.2b)"
    );
}

/// An effect whose watched counter is absent as it would begin never starts.
#[test]
fn a_counter_window_never_starts_without_the_counter() {
    let (mut engine, stack) = setup("Land");
    run(&mut engine, &stack, swamp_while_mire());
    assert_eq!(target_markers(&engine, "subtypeSetModification"), 0);
}

/// `target artifact becomes an artifact creature for as long as this
/// creature remains on the battlefield`: the added type is a watched rule
/// modifier that ends when the source leaves.
#[test]
fn a_source_window_ends_an_added_card_type_when_the_source_leaves() {
    let (mut engine, stack) = setup("Artifact");
    let effects = json!([{
        "kind": "addCardType",
        "object": {"kind": "chosenTarget", "id": "t"},
        "cardType": "Creature",
        "retainExistingTypes": true,
        "duration": {"kind": "whileSourceOnBattlefield"},
    }]);
    assert!(effect_supported(&effects[0]));
    run(&mut engine, &stack, effects);
    let added = |engine: &GameEngine| {
        engine.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryCardType")
                && modifier["objectId"] == "target"
                && modifier.get(WATCH_FIELD).is_some()
        })
    };
    assert!(added(&engine));
    engine.expire_watched_durations();
    assert!(added(&engine), "the source is still on the battlefield");

    engine.state.players[0]
        .battlefield
        .retain(|card| card.instance_id != "source");
    engine.expire_watched_durations();
    assert!(!added(&engine));
}

/// `It loses all abilities for as long as SOURCE remains on the
/// battlefield`: the loss is watched instead of ending with the turn.
#[test]
fn a_source_window_bounds_an_ability_loss() {
    let (mut engine, stack) = setup("Creature");
    let effects = json!([{
        "kind": "installLoseAllAbilities",
        "object": {"kind": "chosenTarget", "id": "t"},
        "duration": {"kind": "whileSourceOnBattlefield"},
    }]);
    assert!(effect_supported(&effects[0]));
    run(&mut engine, &stack, effects);
    let lost = |engine: &GameEngine| {
        engine.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("loseAllAbilities")
                && modifier["cardInstanceId"] == "target"
                && modifier.get("expiresAfterTurn").is_none()
        })
    };
    assert!(lost(&engine));
    engine.state.players[0]
        .battlefield
        .retain(|card| card.instance_id != "source");
    engine.expire_watched_durations();
    assert!(!lost(&engine));
}

/// A per-object counter window is refused by the primitives that keep one
/// watch for the whole effect (a power/toughness change).
#[test]
fn a_counter_window_is_unsupported_where_only_the_source_is_watched() {
    let effect = json!({
        "kind": "modifyPowerToughness",
        "object": {"kind": "chosenTarget", "id": "t"},
        "power": {"kind": "integer", "value": 1},
        "toughness": {"kind": "integer", "value": 1},
        "duration": {"kind": "whileAffectedObjectHasCounter", "counter": "mire"},
    });
    assert!(!watched_duration_supported(&effect["duration"]));
    assert!(object_watched_duration_supported(&effect["duration"]));
}

/// `When this creature leaves the battlefield, the exiled card's owner draws
/// a card`: the performer is the owner of the card linked to the source,
/// not the ability's controller (CR 607.2a, 108.3).
#[test]
fn the_linked_exiled_cards_owner_performs_the_action() {
    let (mut engine, stack) = setup("Creature");
    let (player, index) = engine.permanent_position("target").unwrap();
    // The exile is a zone change of an admitted object.
    let mut target = engine.state.players[player].battlefield[index].clone();
    engine.assign_new_object_incarnation(&mut target).unwrap();
    engine.state.players[player].battlefield[index] = target;
    let last_known_definition = engine.state.players[player].battlefield[index]
        .definition
        .clone();
    engine.exile_permanent("target").unwrap();
    engine
        .register_linked_exiled_permanent(&stack.card, "target", false, &last_known_definition)
        .unwrap();
    let draw = json!([{
        "kind": "drawCards",
        "count": {"kind": "integer", "value": 1},
        "player": {"kind": "controllerOf", "object": {"kind": "self"}},
        "performer": {"kind": "ownerOf", "object": {"kind": "cardExiledWithSource", "link": "pair"}},
    }]);
    assert!(effect_supported(&draw[0]));
    let before = (
        engine.state.players[0].hand.len(),
        engine.state.players[1].hand.len(),
    );
    run(&mut engine, &stack, draw);
    assert_eq!(engine.state.players[0].hand.len(), before.0);
    assert_eq!(engine.state.players[1].hand.len(), before.1 + 1);
}

/// `For as long as that land has a blaze counter on it, it has "..."`: the
/// granted rule carries the counter watch of its object and leaves at the
/// state check after the last counter is removed (CR 611.2b).
#[test]
fn a_granted_rule_ends_with_its_counter_window() {
    let (mut engine, stack) = setup("Land");
    set_counter(&mut engine, "blaze", 1);
    let grant = json!([{
        "kind": "grantAbility",
        "object": {"kind": "chosenTarget", "id": "t"},
        "ability": {"kind": "keywordAbility", "ability": {"kind": "flying"}},
        "duration": {"kind": "whileAffectedObjectHasCounter", "counter": "blaze"},
    }]);
    assert!(effect_supported(&grant[0]));
    run(&mut engine, &stack, grant);
    assert_eq!(target_markers(&engine, "keywordAbility"), 1);

    engine.expire_watched_durations();
    assert_eq!(
        target_markers(&engine, "keywordAbility"),
        1,
        "the counter remains"
    );

    set_counter(&mut engine, "blaze", 0);
    engine.expire_watched_durations();
    assert_eq!(target_markers(&engine, "keywordAbility"), 0);
}

/// A granted rule whose counter is absent as the window would begin is
/// never granted.
#[test]
fn a_granted_rule_never_starts_without_its_counter() {
    let (mut engine, stack) = setup("Land");
    run(
        &mut engine,
        &stack,
        json!([{
            "kind": "grantAbility",
            "object": {"kind": "chosenTarget", "id": "t"},
            "ability": {"kind": "keywordAbility", "ability": {"kind": "flying"}},
            "duration": {"kind": "whileAffectedObjectHasCounter", "counter": "blaze"},
        }]),
    );
    assert_eq!(target_markers(&engine, "keywordAbility"), 0);
}
