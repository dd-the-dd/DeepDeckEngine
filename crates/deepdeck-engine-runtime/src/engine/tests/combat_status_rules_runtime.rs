//! Runtime proofs of the combat-status rules an object clause lowers:
//! `OBJECT becomes blocked` (CR 509.1h), `assigns its combat damage as
//! though it weren't blocked` (CR 510.1c) and `assigns combat damage equal
//! to its toughness rather than its power` (CR 510.1a).
use super::super::static_player_permissions::AS_THOUGH_UNBLOCKED;
use super::*;

/// Picks the option at its index; a forced manner offers no option at all.
struct PickOption(usize);

impl DecisionProvider for PickOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(self.0.min(request.options.len().saturating_sub(1)))
    }
}

fn combatant(id: &str, power: &str, toughness: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Test");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

fn stack_object_of(card: &CardInstance) -> StackObject {
    StackObject {
        id: "stack:combat-status".to_string(),
        controller: card.controller.clone(),
        card: card.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn resolve(engine: &mut GameEngine, effect: &Value, card_id: &str) {
    assert!(effect_supported(effect), "{effect}");
    let (player_index, card_index) = engine
        .permanent_position(card_id)
        .expect("the permanent is on the battlefield");
    let card = engine.state.players[player_index].battlefield[card_index].clone();
    engine
        .execute_effect(
            effect,
            None,
            &stack_object_of(&card),
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut PickOption(0),
        )
        .expect("the effect resolves");
}

fn grant_until_end_of_turn(engine: &mut GameEngine, card_id: &str, keyword: &str) {
    resolve(
        engine,
        &json!({
            "kind": "grantKeyword",
            "object": { "kind": "self" },
            "keyword": keyword,
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }),
        card_id,
    );
}

/// One attacker of player 0 attacking player 1, declared and admitted.
fn attacking_engine(attacker: CardInstance, blockers: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    let attacker_id = attacker.instance_id.clone();
    let mut attacking = attacker;
    attacking.flags.insert("attacking".to_string(), true);
    engine.state.players[0].battlefield = vec![attacking];
    engine.state.players[1].battlefield = blockers;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id,
        defender: TargetRef::Player {
            player_id: "player-1".to_string(),
        },
        defending_player_id: "player-1".to_string(),
    });
    engine
}

fn attack_on_player_one(attacker_id: &str) -> BTreeMap<String, AttackAssignment> {
    BTreeMap::from([(
        attacker_id.to_string(),
        AttackAssignment {
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        },
    )])
}

fn deal_combat_damage(
    engine: &mut GameEngine,
    attacks: &BTreeMap<String, AttackAssignment>,
    blocks: &BTreeMap<String, Vec<String>>,
    choice: usize,
) -> BTreeMap<String, BTreeMap<String, i32>> {
    let assignments = engine
        .choose_combat_damage_assignments(
            &mut PickOption(choice),
            attacks,
            blocks,
            CombatDamageStep::All,
        )
        .expect("combat damage is assigned");
    engine
        .resolve_combat_damage(attacks, blocks, &assignments)
        .expect("combat damage resolves");
    assignments
}

#[test]
fn an_attacker_that_becomes_blocked_deals_no_combat_damage_to_the_player() {
    let mut engine = attacking_engine(combatant("fogged", "3", "3", "player-0"), Vec::new());
    resolve(
        &mut engine,
        &json!({ "kind": "becomeBlocked", "permanent": { "kind": "self" } }),
        "fogged",
    );
    assert!(engine.became_blocked_by_effect("fogged"));
    let attacker = engine.state.players[0].battlefield[0].clone();
    // CR 509.1h: it is a blocked creature although no creature blocks it.
    assert!(engine.permanent_is_blocked(&attacker));
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "attackerBecameBlocked"
                && event.card_instance_id.as_deref() == Some("fogged"))
    );
    let mut attacks = attack_on_player_one("fogged");
    let mut blocks = BTreeMap::new();
    engine.prune_removed_from_combat(&mut attacks, &mut blocks);
    assert_eq!(blocks["fogged"], Vec::<String>::new());
    let assignments = deal_combat_damage(&mut engine, &attacks, &blocks, 0);
    assert!(assignments.is_empty());
    assert_eq!(engine.state.players[1].life, 20);
}

#[test]
fn a_permanent_that_is_not_attacking_does_not_become_blocked() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![combatant("idle", "2", "2", "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    resolve(
        &mut engine,
        &json!({ "kind": "becomeBlocked", "permanent": { "kind": "self" } }),
        "idle",
    );
    assert!(!engine.became_blocked_by_effect("idle"));
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "attackerBecameBlocked")
    );
}

#[test]
fn an_as_though_unblocked_marker_forces_the_damage_onto_the_player() {
    let mut engine = attacking_engine(
        combatant("focused", "4", "4", "player-0"),
        vec![combatant("wall", "2", "2", "player-1")],
    );
    grant_until_end_of_turn(
        &mut engine,
        "focused",
        "assignsCombatDamageAsThoughUnblocked",
    );
    let attacks = attack_on_player_one("focused");
    let blocks = BTreeMap::from([("focused".to_string(), vec!["wall".to_string()])]);
    // The provider would decline an offered permission: the marker offers
    // no choice (CR 510.1c).
    let assignments = deal_combat_damage(&mut engine, &attacks, &blocks, 1);
    assert!(assignments["focused"].contains_key(AS_THOUGH_UNBLOCKED));
    assert_eq!(engine.state.players[1].life, 16);
    // The blocker still deals its damage to the attacker.
    let (player_index, card_index) = engine
        .permanent_position("focused")
        .expect("the attacker survives");
    assert_eq!(
        engine.state.players[player_index].battlefield[card_index].damage_marked,
        2
    );
}

#[test]
fn a_blocked_attacker_without_blockers_still_assigns_as_though_unblocked() {
    let mut engine = attacking_engine(combatant("focused", "3", "3", "player-0"), Vec::new());
    resolve(
        &mut engine,
        &json!({ "kind": "becomeBlocked", "permanent": { "kind": "self" } }),
        "focused",
    );
    grant_until_end_of_turn(
        &mut engine,
        "focused",
        "assignsCombatDamageAsThoughUnblocked",
    );
    let mut attacks = attack_on_player_one("focused");
    let mut blocks = BTreeMap::new();
    engine.prune_removed_from_combat(&mut attacks, &mut blocks);
    deal_combat_damage(&mut engine, &attacks, &blocks, 0);
    assert_eq!(engine.state.players[1].life, 17);
}

#[test]
fn a_toughness_marker_makes_toughness_the_assigned_combat_damage() {
    let mut engine = attacking_engine(combatant("wall-walker", "1", "4", "player-0"), Vec::new());
    let attacker = engine.state.players[0].battlefield[0].clone();
    assert_eq!(engine.combat_damage_power(&attacker), 1);
    grant_until_end_of_turn(
        &mut engine,
        "wall-walker",
        "assignsCombatDamageUsingToughness",
    );
    let attacker = engine.state.players[0].battlefield[0].clone();
    assert_eq!(engine.combat_damage_power(&attacker), 4);
    let attacks = attack_on_player_one("wall-walker");
    deal_combat_damage(&mut engine, &attacks, &BTreeMap::new(), 0);
    assert_eq!(engine.state.players[1].life, 16);
}
