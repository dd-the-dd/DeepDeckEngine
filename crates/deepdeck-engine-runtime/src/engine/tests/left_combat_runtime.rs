//! Permanents that leave combat (CR 506.4): one that left the battlefield and
//! came back is a new object (CR 400.7) that neither attacks, blocks nor is
//! attacked, as is one that changed controllers, phased out or lost the card
//! type it needs. What it blocked stays blocked (CR 509.1h), and a permanent
//! put onto the battlefield attacking (CR 508.4) does attack.
use super::super::entering_attacking::AdmittedDefenders;
use super::*;

const DIES_AND_RETURNS: &str =
    "When this creature dies, return it to the battlefield under its owner's control.";

fn parsed_rules(text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Combat Leaver".to_string(),
        type_line: "Creature - Spirit".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn creature(id: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Spirit");
    definition.power = Some("3".to_string());
    definition.toughness = Some("4".to_string());
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

/// Priority is asked only of a player with something to do.
fn land(owner: &str) -> CardInstance {
    test_instance(
        &format!("land-{owner}"),
        test_definition("land", "Basic Land - Plains"),
        owner,
    )
}

/// Declares every attack and the first block, passes priority, and keeps the
/// combat state seen at the last priority of the declare-blockers step.
#[derive(Default)]
struct AttackAndBlock {
    blocked: bool,
    seen: Option<CombatState>,
}

impl DecisionProvider for AttackAndBlock {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let position = |kind: ActionKind| {
            request
                .options
                .iter()
                .position(|action| action.kind == kind)
        };
        match request.kind {
            DecisionKind::Attackers => {
                position(ActionKind::DeclareAttacker).or(position(ActionKind::FinishAttackers))
            }
            DecisionKind::Blockers if !self.blocked => {
                self.blocked = true;
                position(ActionKind::DeclareBlocker)
            }
            DecisionKind::Blockers => position(ActionKind::FinishBlockers),
            DecisionKind::Priority => {
                if state.step == GameStep::DeclareBlockers {
                    self.seen = Some(state.combat.clone());
                }
                position(ActionKind::PassPriority)
            }
            _ => Some(0),
        }
        .ok_or_else(|| EngineError::new("scripted combat action is unavailable"))
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        true
    }
}

fn on_battlefield<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    let (player_index, card_index) = engine
        .permanent_position(id)
        .unwrap_or_else(|| panic!("{id} is on the battlefield"));
    &engine.state.players[player_index].battlefield[card_index]
}

/// `raider` attacks `defender`, blocked by `guard` when `blocked`, as a
/// configured position states it: no declaration event was recorded.
fn declared_combat(defender: TargetRef, blocked: bool) -> GameEngine {
    let mut engine = test_engine(2);
    let mut raider = creature("raider", "player-0");
    raider.flags.insert("attacking".to_string(), true);
    let mut guard = creature("guard", "player-1");
    guard.flags.insert("blocking".to_string(), blocked);
    let mut walker_definition = test_definition("walker", "Planeswalker - Test");
    walker_definition
        .rules
        .push(json!({ "startingLoyalty": { "kind": "integer", "value": 5 } }));
    let mut walker = test_instance("walker", walker_definition, "player-1");
    walker.counters.insert("loyalty".to_string(), 5);
    engine.state.players[0].battlefield = vec![raider];
    engine.state.players[1].battlefield = vec![guard, walker];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.step = GameStep::DeclareBlockers;
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: "raider".to_string(),
        defender,
        defending_player_id: "player-1".to_string(),
    });
    if blocked {
        engine.state.combat.blockers.push(DeclaredBlocker {
            attacker_id: "raider".to_string(),
            blocker_id: "guard".to_string(),
        });
    }
    engine
}

fn player_one() -> TargetRef {
    TargetRef::Player {
        player_id: "player-1".to_string(),
    }
}

fn effect_source(engine: &GameEngine) -> StackObject {
    StackObject {
        id: "stack:left-combat".to_string(),
        controller: "player-0".to_string(),
        card: on_battlefield(engine, "raider").clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn blink(engine: &mut GameEngine, id: &str) {
    let mut stack_object = effect_source(engine);
    stack_object.targets.insert(
        "blinked".to_string(),
        TargetRef::Permanent {
            instance_id: id.to_string(),
        },
    );
    let effect = json!({
        "kind": "blinkPermanent",
        "permanent": { "kind": "chosenTarget", "id": "blinked" },
    });
    assert!(effect_supported(&effect));
    let before = engine.object_identity_value(id);
    engine
        .execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the blink resolves");
    assert_ne!(engine.object_identity_value(id), before);
}

/// The attacks and blocks `run_combat` held before the departure under test.
type HeldCombat = (
    BTreeMap<String, AttackAssignment>,
    BTreeMap<String, Vec<String>>,
);

fn held(engine: &GameEngine) -> HeldCombat {
    let attacks = engine
        .state
        .combat
        .attackers
        .iter()
        .map(|attack| {
            (
                attack.attacker_id.clone(),
                AttackAssignment {
                    defender: attack.defender.clone(),
                    defending_player_id: attack.defending_player_id.clone(),
                },
            )
        })
        .collect();
    let mut blocks = BTreeMap::<String, Vec<String>>::new();
    for block in &engine.state.combat.blockers {
        blocks
            .entry(block.attacker_id.clone())
            .or_default()
            .push(block.blocker_id.clone());
    }
    (attacks, blocks)
}

fn deal_combat_damage(engine: &mut GameEngine, (mut attacks, mut blocks): HeldCombat) {
    engine.prune_removed_from_combat(&mut attacks, &mut blocks);
    let assignments = engine
        .choose_combat_damage_assignments(
            &mut EmeritusDecisionProvider,
            &attacks,
            &blocks,
            CombatDamageStep::All,
        )
        .expect("combat damage is assigned");
    engine
        .resolve_combat_damage(&attacks, &blocks, &assignments)
        .expect("combat damage resolves");
}

#[test]
fn an_attacker_that_left_and_returned_is_not_attacking() {
    for leaves in [
        format!("Whenever this creature attacks, sacrifice it.\n{DIES_AND_RETURNS}"),
        "Whenever this creature attacks, exile it, then return it to the battlefield under its owner's control."
            .to_string(),
    ] {
        let mut engine = test_engine(2);
        let mut leaver = creature("leaver", "player-0");
        leaver.definition.rules = parsed_rules(&leaves);
        engine.state.players[0].battlefield = vec![
            leaver,
            creature("raider", "player-0"),
            land("player-0"),
        ];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = AttackAndBlock::default();
        engine.run_combat(&mut provider).expect("combat completes");
        assert!(!on_battlefield(&engine, "leaver").tapped, "{leaves}");
        let seen = provider.seen.expect("blockers are declared");
        assert_eq!(
            seen.attackers
                .iter()
                .map(|attack| attack.attacker_id.as_str())
                .collect::<Vec<_>>(),
            ["raider"],
            "{leaves}"
        );
        // Only the creature still attacking deals its 3 damage.
        assert_eq!(engine.state.players[1].life, 17, "{leaves}");
    }
}

#[test]
fn a_blocker_that_left_and_returned_is_not_blocking_and_its_attacker_stays_blocked() {
    for leaves in [
        format!("Whenever this creature blocks, sacrifice it.\n{DIES_AND_RETURNS}"),
        "Whenever this creature blocks, exile it, then return it to the battlefield under its owner's control."
            .to_string(),
    ] {
        let mut engine = test_engine(2);
        let mut leaver = creature("leaver", "player-1");
        leaver.definition.rules = parsed_rules(&leaves);
        engine.state.players[0].battlefield = vec![creature("raider", "player-0"), land("player-0")];
        engine.state.players[1].battlefield = vec![leaver];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = AttackAndBlock::default();
        engine.run_combat(&mut provider).expect("combat completes");
        assert!(provider.blocked, "{leaves}");
        let seen = provider.seen.expect("blockers are declared");
        assert!(seen.blockers.is_empty(), "{leaves}");
        assert_eq!(seen.attackers.len(), 1, "{leaves}");
        assert_eq!(engine.state.players[1].life, 20, "{leaves}");
        assert_eq!(on_battlefield(&engine, "leaver").damage_marked, 0);
        assert_eq!(on_battlefield(&engine, "raider").damage_marked, 0);
    }
}

#[test]
fn a_blinked_blocker_of_a_configured_position_leaves_its_attacker_blocked() {
    let mut engine = declared_combat(player_one(), true);
    let before = held(&engine);
    blink(&mut engine, "guard");
    assert!(engine.state.combat.blockers.is_empty());
    assert!(engine.permanent_is_blocked(on_battlefield(&engine, "raider")));
    deal_combat_damage(&mut engine, before);
    assert_eq!(engine.state.players[1].life, 20);
    assert_eq!(on_battlefield(&engine, "guard").damage_marked, 0);
}

#[test]
fn a_creature_put_onto_the_battlefield_attacking_attacks() {
    // `fresh` was never in combat; `raider` was blocked, left and is put back
    // attacking: the new object is an unblocked attacker.
    for (id, blocked) in [("fresh", false), ("raider", true)] {
        let mut engine = declared_combat(player_one(), blocked);
        let before = held(&engine);
        if id == "raider" {
            blink(&mut engine, "raider");
            assert!(engine.state.combat.attackers.is_empty());
        } else {
            engine.install_prepared_battlefield_entries(vec![(0, creature("fresh", "player-0"))]);
        }
        let stack_object = effect_source(&engine);
        engine
            .put_permanent_into_combat_attacking(
                id,
                &AdmittedDefenders::Exactly(&player_one()),
                &stack_object,
                &mut EmeritusDecisionProvider,
            )
            .expect("the entry joins combat");
        let entered = on_battlefield(&engine, id).clone();
        assert_eq!(entered.flags.get("attacking"), Some(&true));
        assert!(!engine.permanent_is_blocked(&entered));
        let attackers = engine.state.combat.attackers.len();
        assert_eq!(attackers, if id == "raider" { 1 } else { 2 });
        deal_combat_damage(&mut engine, before);
        let dealt = 3 * i32::try_from(attackers).expect("a small count");
        assert_eq!(engine.state.players[1].life, 20 - dealt, "{id}");
    }
}

#[test]
fn a_planeswalker_that_left_and_returned_is_not_attacked() {
    let mut engine = declared_combat(
        TargetRef::Permanent {
            instance_id: "walker".to_string(),
        },
        false,
    );
    let before = held(&engine);
    blink(&mut engine, "walker");
    // CR 506.4c: its attacker stays in combat, attacking nothing.
    assert_eq!(engine.state.combat.attackers.len(), 1);
    let loyalty = on_battlefield(&engine, "walker").counters.clone();
    deal_combat_damage(&mut engine, before);
    assert_eq!(on_battlefield(&engine, "walker").counters, loyalty);
    assert_eq!(engine.state.players[1].life, 20);
}

#[test]
fn a_permanent_that_changes_controllers_or_phases_out_leaves_combat() {
    for id in ["raider", "guard"] {
        for phases_out in [false, true] {
            let mut engine = declared_combat(player_one(), true);
            if phases_out {
                engine.phase_out_permanent(id);
            } else {
                let other = if id == "raider" {
                    "player-1"
                } else {
                    "player-0"
                };
                engine
                    .change_permanent_controller(id, other)
                    .expect("control changes");
                let permanent = on_battlefield(&engine, id);
                assert!(!permanent.flags.contains_key("attacking"));
                assert!(!permanent.flags.contains_key("blocking"));
            }
            assert!(engine.state.combat.blockers.is_empty(), "{id}");
            assert_eq!(
                engine.state.combat.attackers.is_empty(),
                id == "raider",
                "{id}"
            );
        }
    }
}

#[test]
fn a_combatant_that_stops_being_a_creature_leaves_combat() {
    let mut engine = declared_combat(player_one(), true);
    engine.check_state_based_actions();
    assert_eq!(engine.state.combat.blockers.len(), 1);
    let (player_index, card_index) = engine.permanent_position("guard").expect("guard");
    engine.state.players[player_index].battlefield[card_index]
        .definition
        .type_line = "Artifact".to_string();
    engine.check_state_based_actions();
    assert!(engine.state.combat.blockers.is_empty());
    assert!(engine.permanent_is_blocked(on_battlefield(&engine, "raider")));
}
