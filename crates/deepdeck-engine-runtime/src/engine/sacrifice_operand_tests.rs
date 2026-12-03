//! Non-choice sacrifice operands (CR 701.21a): every permanent of a query,
//! and a set an earlier action bound. Neither asks the sacrificing player to
//! choose; only permanents the sacrificing player controls are sacrificed.
use super::*;
use serde_json::json;

/// Any decision request is a failure: these sacrifices make no choice.
struct NoChoice;
impl DecisionProvider for NoChoice {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        panic!(
            "a non-choice sacrifice asked {} to decide",
            request.player_id
        );
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{0}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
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
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2107,
    )
    .unwrap()
}

fn stack(source: &CardInstance) -> StackObject {
    StackObject {
        id: "instruction".to_string(),
        controller: source.controller.clone(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn add(e: &mut GameEngine, controller: usize, id: &str, type_line: &str) -> CardInstance {
    let index = 1000
        + e.state
            .players
            .iter()
            .map(|p| p.battlefield.len() + p.graveyard.len())
            .sum::<usize>();
    let card = card_instance(
        &format!("player-{controller}"),
        &definition(id, type_line),
        index,
    );
    e.state.players[controller].battlefield.push(card);
    e.admit_explicit_test_fixture_objects()
        .expect("fixture construction admission before references or snapshots");
    e.state.players[controller]
        .battlefield
        .last()
        .unwrap()
        .clone()
}

fn battlefield_ids(e: &GameEngine, player: usize) -> Vec<String> {
    e.state.players[player]
        .battlefield
        .iter()
        .map(|card| card.definition.id.clone())
        .collect()
}

fn sacrificed(e: &GameEngine) -> usize {
    e.state
        .events
        .iter()
        .filter(|event| event.kind == "permanentSacrificed")
        .count()
}

fn run(
    e: &mut GameEngine,
    effect: Value,
    source: &StackObject,
    bindings: &mut BTreeMap<String, RuntimeBinding>,
) {
    assert!(effect_supported(&effect), "{effect}");
    let mut decisions = BTreeMap::new();
    e.execute_effects(
        &json!([effect]),
        source,
        bindings,
        &mut decisions,
        &mut NoChoice,
    )
    .unwrap();
}

/// `sacrifice each other creature you control`: the controller's matching
/// permanents but the source leave at once, with no choice; another
/// player's creature and the controller's land stay.
#[test]
fn every_matching_permanent_but_the_source_is_sacrificed_without_a_choice() {
    let mut e = engine();
    let source = add(&mut e, 0, "source", "Creature");
    add(&mut e, 0, "bear", "Creature");
    add(&mut e, 0, "ox", "Creature");
    add(&mut e, 0, "forest", "Land");
    add(&mut e, 1, "rival", "Creature");
    let controller = json!({"kind":"controllerOf","object":{"kind":"self"}});
    let effect = json!({
        "kind":"sacrificePermanents", "player":controller,
        "objects":{
            "kind":"eachPermanent", "player":controller,
            "where":{"kind":"cardTypeContains","value":"Creature"},
            "excludeSource":true,
        },
    });
    run(&mut e, effect, &stack(&source), &mut BTreeMap::new());
    assert_eq!(battlefield_ids(&e, 0), ["source", "forest"]);
    assert_eq!(battlefield_ids(&e, 1), ["rival"]);
    assert_eq!(e.state.players[0].graveyard.len(), 2);
    assert_eq!(sacrificed(&e), 2);
}

/// `each player sacrifices all creatures they control`: every member's own
/// creatures, one batch, no choice (Living Death's middle step).
#[test]
fn every_player_sacrifices_all_of_their_own_matching_permanents() {
    let mut e = engine();
    let source = card_instance("player-0", &definition("spell", "Sorcery"), 9999);
    add(&mut e, 0, "bear", "Creature");
    add(&mut e, 0, "forest", "Land");
    add(&mut e, 1, "rival", "Creature");
    add(&mut e, 1, "rival-artifact", "Artifact");
    let players = json!({"kind":"eachPlayer"});
    let effect = json!({
        "kind":"sacrificePermanents", "player":players,
        "objects":{
            "kind":"eachPermanent", "player":players,
            "where":{"kind":"cardTypeContains","value":"Creature"},
        },
    });
    run(&mut e, effect, &stack(&source), &mut BTreeMap::new());
    assert_eq!(battlefield_ids(&e, 0), ["forest"]);
    assert_eq!(battlefield_ids(&e, 1), ["rival-artifact"]);
    assert_eq!(sacrificed(&e), 2);
}

/// `create two tokens ... Sacrifice them`: the bound set is sacrificed by
/// its controller with no choice; a member another player controls now is
/// not sacrificed by the instruction's performer (CR 701.21a).
#[test]
fn a_bound_set_is_sacrificed_only_where_the_performer_controls_it() {
    let mut e = engine();
    let source = card_instance("player-0", &definition("spell", "Sorcery"), 9999);
    let first = add(&mut e, 0, "token-a", "Creature");
    let second = add(&mut e, 0, "token-b", "Creature");
    let stolen = add(&mut e, 1, "token-c", "Creature");
    add(&mut e, 0, "unbound", "Creature");
    let mut bindings = BTreeMap::new();
    bindings.insert(
        "createdTokens".to_string(),
        RuntimeBinding::Objects(vec![
            first.instance_id.clone(),
            second.instance_id.clone(),
            stolen.instance_id.clone(),
        ]),
    );
    let effect = json!({
        "kind":"sacrificePermanents",
        "player":{"kind":"controllerOf","object":{"kind":"self"}},
        "objects":{"kind":"boundObjects","binding":"createdTokens"},
    });
    run(&mut e, effect, &stack(&source), &mut bindings);
    assert_eq!(battlefield_ids(&e, 0), ["unbound"]);
    assert_eq!(battlefield_ids(&e, 1), ["token-c"]);
    assert_eq!(sacrificed(&e), 2);
}

/// `sacrifice that creature`: one bound permanent the controller controls.
#[test]
fn one_bound_permanent_is_sacrificed_without_a_choice() {
    let mut e = engine();
    let source = card_instance("player-0", &definition("spell", "Sorcery"), 9999);
    let victim = add(&mut e, 0, "victim", "Creature");
    add(&mut e, 0, "bystander", "Creature");
    let mut bindings = BTreeMap::new();
    bindings.insert(
        "moved".to_string(),
        RuntimeBinding::Objects(vec![victim.instance_id.clone()]),
    );
    let effect = json!({
        "kind":"sacrificePermanent",
        "permanent":{"kind":"singleBoundObject","binding":"moved"},
    });
    run(&mut e, effect, &stack(&source), &mut bindings);
    assert_eq!(battlefield_ids(&e, 0), ["bystander"]);
    assert_eq!(sacrificed(&e), 1);
}
