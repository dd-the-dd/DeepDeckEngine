//! Real Oracle text -> primitive IR -> engine behavior for batch 27 stack
//! copies: one copy for each other object the original's one target could
//! be, each copy targeting a different one of those objects (CR 707.10c,
//! Precursor Golem). The copies' targets are fixed, so none is offered a
//! new-targets choice; an original with several target objects gets no copy.
use super::*;

const PRECURSOR_GOLEM: &str = "When this creature enters, create two 3/3 colorless Golem artifact creature tokens.\nWhenever a player casts an instant or sorcery spell that targets only a single Golem, that player copies that spell for each other Golem that spell could target. Each copy targets a different one of those Golems.";

const MIRRORWING_DRAGON: &str = "Flying\nWhenever a player casts an instant or sorcery spell that targets only this creature, that player copies that spell for each other creature they control that the spell could target. Each copy targets a different one of those creatures.";

fn per_target_copy_effect() -> Value {
    copy_trigger_effect(
        "Precursor Golem",
        "Artifact Creature \u{2014} Golem",
        PRECURSOR_GOLEM,
    )
}

/// The `copyStackItem` of the second ability of a real card.
fn copy_trigger_effect(name: &str, type_line: &str, text: &str) -> Value {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{5}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical");
    let rule = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .nth(1)
        .expect("the copy trigger is the second ability");
    assert!(rule_is_executable(&rule), "{rule:#}");
    let copy = rule["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|effect| effect["kind"].as_str() == Some("copyStackItem"))
        .unwrap_or_else(|| panic!("a copyStackItem effect in {rule:#}"))
        .clone();
    assert!(copy.get("forEachOtherTarget").is_some(), "{copy:#}");
    assert_ne!(copy["mayChooseNewTargets"], json!(true), "{copy:#}");
    copy
}

/// An instant whose target words each choose one creature (`slots`).
fn targeting_spell(slots: &[&str]) -> CardInstance {
    let mut definition = test_definition("spark", "Instant");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": slots.iter().map(|slot| json!({
                "id": slot,
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "permanents",
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            })).collect::<Vec<_>>(),
        },
        "effects": [],
    })];
    test_instance("spark", definition, "player-0")
}

fn creature(id: &str, type_line: &str, controller: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), controller)
}

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.options.is_empty() {
            return Err(EngineError::new(format!("{} offers no option", request.id)));
        }
        Ok(0)
    }
}

/// Places the Golem board, the spell targeting `targets`, and the copy
/// trigger of Precursor Golem observing that cast; returns the trigger.
fn golem_board(engine: &mut GameEngine, targets: &[(&str, &str)]) -> StackObject {
    let golem = creature("precursor", "Artifact Creature \u{2014} Golem", "player-0");
    engine.state.players[0].battlefield = vec![
        golem.clone(),
        creature("golem-b", "Artifact Creature \u{2014} Golem", "player-0"),
        creature("bear", "Creature \u{2014} Bear", "player-0"),
    ];
    engine.state.players[1].battlefield = vec![
        creature("golem-c", "Artifact Creature \u{2014} Golem", "player-1"),
        creature("wolf", "Creature \u{2014} Wolf", "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let slots = targets.iter().map(|(slot, _)| *slot).collect::<Vec<_>>();
    let spell = StackObject {
        id: "stack:spark".to_string(),
        controller: "player-0".to_string(),
        card: targeting_spell(&slots),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: targets
            .iter()
            .map(|(slot, id)| {
                (
                    slot.to_string(),
                    TargetRef::Permanent {
                        instance_id: id.to_string(),
                    },
                )
            })
            .collect(),
    };
    engine.state.stack.push(spell);
    StackObject {
        id: "stack:precursor-trigger".to_string(),
        controller: "player-0".to_string(),
        card: golem,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        // A cast trigger records the spell and its caster (`that player`).
        decisions: BTreeMap::from([
            ("triggeringStackId".to_string(), json!("stack:spark")),
            ("triggeringPlayerId".to_string(), json!("player-0")),
        ]),
        targets: BTreeMap::new(),
    }
}

/// `that player copies that spell for each other Golem that spell could
/// target. Each copy targets a different one of those Golems.`: the spell
/// targets one Golem; each other Golem a creature target could be (either
/// controller's) gets exactly one copy targeting it, and the non-Golem
/// creature gets none.
#[test]
fn each_other_legal_golem_gets_one_copy_targeting_it() {
    let copy = per_target_copy_effect();
    let mut engine = test_engine(2);
    let trigger = golem_board(&mut engine, &[("targetCreature", "precursor")]);
    let mut decisions = trigger.decisions.clone();
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([copy]),
        &trigger,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut FirstOption,
    )
    .expect("the per-target copies are created");
    let copies = engine
        .state
        .stack
        .iter()
        .filter(|object| object.id != "stack:spark")
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 2, "one copy per other Golem: {copies:#?}");
    let mut targeted = copies
        .iter()
        .map(|object| match object.targets.get("targetCreature") {
            Some(TargetRef::Permanent { instance_id }) => instance_id.clone(),
            other => panic!("each copy targets a permanent: {other:?}"),
        })
        .collect::<Vec<_>>();
    targeted.sort();
    assert_eq!(targeted, ["golem-b", "golem-c"], "distinct Golem targets");
    assert!(copies.iter().all(|object| object.controller == "player-0"));
    let original = engine
        .state
        .stack
        .iter()
        .find(|object| object.id == "stack:spark")
        .expect("the original stays on the stack");
    assert_eq!(
        original.targets.get("targetCreature"),
        Some(&TargetRef::Permanent {
            instance_id: "precursor".to_string()
        }),
        "the original keeps its target"
    );
}

/// An original whose two target words name two different objects has no
/// single target to change (CR 707.10c): the instruction creates no copy,
/// rather than approximating one copy per object or failing the resolution.
#[test]
fn an_original_with_two_target_objects_gets_no_copy() {
    let copy = per_target_copy_effect();
    let mut engine = test_engine(2);
    let trigger = golem_board(
        &mut engine,
        &[
            ("targetCreature", "precursor"),
            ("targetCreature:1", "golem-b"),
        ],
    );
    let mut decisions = trigger.decisions.clone();
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([copy]),
        &trigger,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut FirstOption,
    )
    .expect("the resolution continues without a copy");
    assert_eq!(engine.state.stack.len(), 1, "no copy was created");
}

/// The objects a copy could target are read for the copy's controller (CR
/// 707.10c): when the source's controller copies an opponent's spell whose
/// target word reads `target creature you control`, the other legal targets
/// are the copier's creatures, not the caster's.
#[test]
fn per_target_copy_candidates_are_read_for_the_copy_controller() {
    let mut copy = per_target_copy_effect();
    // The source's controller performs the copy instead of the caster: no
    // `that player` performer, so `controllerOf self` is the copier.
    copy.as_object_mut()
        .expect("the copy effect is an object")
        .remove("performer");
    assert_eq!(
        copy["controller"],
        json!({ "kind": "controllerOf", "object": { "kind": "self" } })
    );
    copy["forEachOtherTarget"]["anyOf"] = json!([{
        "kind": "permanents",
        "where": { "kind": "cardTypeContains", "value": "Creature" },
    }]);
    let copier_targets = |caster: &str| {
        let mut engine = test_engine(2);
        let trigger = golem_board(&mut engine, &[("targetCreature", "golem-c")]);
        let spell = engine
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == "stack:spark")
            .expect("the spell is on the stack");
        spell.controller = caster.to_string();
        spell.card.controller = caster.to_string();
        // `target creature you control`.
        spell.card.definition.rules[0]["declaration"]["decisions"][0]["candidates"]["controller"] =
            json!({ "kind": "controllerOf", "object": { "kind": "self" } });
        let mut decisions = trigger.decisions.clone();
        execute_effects_at_resolution_start(
            &mut engine,
            &json!([copy.clone()]),
            &trigger,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut FirstOption,
        )
        .expect("the copies are created");
        let mut targeted = engine
            .state
            .stack
            .iter()
            .filter(|object| object.id != "stack:spark")
            .map(|object| {
                assert_eq!(
                    object.controller, "player-0",
                    "the copier controls each copy"
                );
                match object.targets.get("targetCreature") {
                    Some(TargetRef::Permanent { instance_id }) => instance_id.clone(),
                    other => panic!("each copy targets a permanent: {other:?}"),
                }
            })
            .collect::<Vec<_>>();
        targeted.sort();
        targeted
    };
    // The opponent's spell targets their own Golem: a copy the copier
    // controls could target only the copier's creatures.
    assert_eq!(copier_targets("player-1"), ["bear", "golem-b", "precursor"]);
    // Sibling: the copier's own spell reads the same population.
    assert_eq!(copier_targets("player-0"), ["bear", "golem-b", "precursor"]);
}

/// `that player copies that spell for each other creature they control`
/// (Mirrorwing Dragon): the caster performs the copy, so `they control`
/// names the caster's creatures, not the source controller's, and the
/// copies are the caster's (CR 608.2c, 707.10).
#[test]
fn a_performer_copy_reads_its_controller_relation_from_the_caster() {
    let copy = copy_trigger_effect(
        "Mirrorwing Dragon",
        "Creature \u{2014} Dragon",
        MIRRORWING_DRAGON,
    );
    let mut engine = test_engine(2);
    let mut trigger = golem_board(&mut engine, &[("targetCreature", "precursor")]);
    if let Some(spell) = engine
        .state
        .stack
        .iter_mut()
        .find(|object| object.id == "stack:spark")
    {
        spell.controller = "player-1".to_string();
    }
    trigger
        .decisions
        .insert("triggeringPlayerId".to_string(), json!("player-1"));
    let mut decisions = trigger.decisions.clone();
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([copy]),
        &trigger,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut FirstOption,
    )
    .expect("the caster's copies are created");
    let copies = engine
        .state
        .stack
        .iter()
        .filter(|object| object.id != "stack:spark")
        .collect::<Vec<_>>();
    let mut targeted = copies
        .iter()
        .map(|object| match object.targets.get("targetCreature") {
            Some(TargetRef::Permanent { instance_id }) => instance_id.clone(),
            other => panic!("each copy targets a permanent: {other:?}"),
        })
        .collect::<Vec<_>>();
    targeted.sort();
    assert_eq!(targeted, ["golem-c", "wolf"], "only the caster's creatures");
    assert!(copies.iter().all(|object| object.controller == "player-1"));
}
