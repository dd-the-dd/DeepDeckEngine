//! Real Oracle text -> primitive IR -> engine behavior for the batch-28
//! Legacy residual clusters: a cast prohibition over the complement of the
//! casters' own hands (CR 601.2a, 400.1), a protection quality naming the
//! kind of its source (CR 702.16a-f), a targeted subject sharing one
//! indefinite article (CR 115.1) and a filtered targeting spell, and a copy
//! permission naming the one copy of a sentence that continues after it
//! (CR 707.10c). The parser side is pinned by the parser fixture
//! `legacy-residual-sibling-clusters-batch28.json`.
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.diagnostics
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn parsed_card(
    instance_id: &str,
    owner: &str,
    name: &str,
    type_line: &str,
    oracle: &str,
) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    definition.name = name.to_string();
    definition.rules = parsed_rules(name, type_line, oracle);
    test_instance(instance_id, definition, owner)
}

fn plain_card(instance_id: &str, owner: &str, type_line: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(instance_id, type_line);
    definition.mana_cost = mana_cost.to_string();
    test_instance(instance_id, definition, owner)
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn triggers_from(engine: &GameEngine, instance_id: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| {
            event.kind == "triggeredAbilityPutOnStack"
                && event.card_instance_id.as_deref() == Some(instance_id)
        })
        .count()
}

/// A stack object of `controller` targeting `targets`: a spell of
/// `type_line`, or an activated ability when `type_line` is `None`.
fn push_targeting_object(
    engine: &mut GameEngine,
    controller: &str,
    stack_id: &str,
    type_line: Option<&str>,
    targets: &BTreeMap<String, TargetRef>,
) {
    engine.state.stack.push(StackObject {
        id: stack_id.to_string(),
        controller: controller.to_string(),
        card: plain_card(stack_id, controller, type_line.unwrap_or("Artifact"), "{1}"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: type_line.is_none().then(|| "activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: targets.clone(),
    });
}

/// A targeting instant of the given mana cost (its colors).
fn targeting_instant(id: &str, mana_cost: &str) -> CardDefinition {
    let mut spell = test_definition(id, "Instant");
    spell.mana_cost = mana_cost.to_string();
    spell.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetCreature",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                // `target creature an opponent controls`: the caster's own
                // creatures are no candidates, so only the protected one is.
                "candidates": {
                    "kind": "permanents",
                    "controller": {
                        "kind": "opponentsOf",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                    "where": { "kind": "cardTypeContains", "value": "Creature" },
                },
            }],
        },
        "effects": [{
            "kind": "destroyPermanent",
            "permanent": { "kind": "chosenTarget", "id": "targetCreature" },
        }],
    })];
    spell
}

/// Drannith Magistrate: an opponent's cast from a graveyard (flashback),
/// exile or the command zone is prohibited; a cast from their own hand is
/// not, and the Magistrate's controller is not prohibited at all.
#[test]
fn drannith_prohibits_opponent_casts_from_anywhere_but_their_own_hand() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![parsed_card(
        "drannith",
        "player-0",
        "Drannith Magistrate",
        "Creature \u{2014} Human Wizard",
        "Your opponents can't cast spells from anywhere other than their hands.",
    )];
    admit(&mut engine);
    let spell = test_definition("flashback-spell", "Sorcery");
    let opponent = Some("player-1");
    for zone in ["graveyard", "exile", "library", "commandZone"] {
        assert!(
            engine.spell_cast_from_zone_prohibited("player-1", zone, opponent, &spell),
            "{zone}"
        );
    }
    assert!(!engine.spell_cast_from_zone_prohibited("player-1", "hand", opponent, &spell));
    // A hand that is not the caster's own (CR 400.3) is still prohibited.
    assert!(engine.spell_cast_from_zone_prohibited("player-1", "hand", Some("player-0"), &spell));
    // The controller is not one of the prohibited players (CR 101.2).
    assert!(!engine.spell_cast_from_zone_prohibited(
        "player-0",
        "graveyard",
        Some("player-0"),
        &spell
    ));
}

/// Emrakul: a red spell can't target it (CR 702.16b), a colorless spell
/// can, and a red creature can still block it: the quality names spells
/// only (CR 702.16f).
#[test]
fn emrakul_protection_covers_colored_spells_but_not_colored_permanents() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![parsed_card(
        "emrakul",
        "player-0",
        "Emrakul, the Aeons Torn",
        "Legendary Creature \u{2014} Eldrazi",
        "Flying, protection from spells that are one or more colors, annihilator 6",
    )];
    engine.state.players[1].battlefield = vec![plain_card(
        "red-dragon",
        "player-1",
        "Creature \u{2014} Dragon",
        "{R}",
    )];
    admit(&mut engine);
    let declarations = |spell: &CardDefinition| {
        engine
            .declarations_for_card(spell, "player-1")
            .expect("declarations evaluate")
            .len()
    };
    assert_eq!(declarations(&targeting_instant("red", "{1}{R}")), 0);
    assert_eq!(declarations(&targeting_instant("colorless", "{2}")), 1);
    let emrakul = &engine.state.players[0].battlefield[0];
    let dragon = &engine.state.players[1].battlefield[0];
    assert!(!engine.permanent_is_protected_from_card(emrakul, &dragon.definition));
}

/// Loki, God of Mischief: an ability you control targeting a player (the
/// shared-article member) triggers once; a second targeting ability the
/// same turn does not (CR 603.2, `This ability triggers only once each
/// turn`), and a spell is not an ability.
#[test]
fn loki_draws_once_each_turn_for_a_player_target_of_your_ability() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![parsed_card(
        "loki",
        "player-0",
        "Loki, God of Mischief",
        "Legendary Creature \u{2014} God",
        "Whenever a player or permanent becomes the target of an ability you control, draw a card. This ability triggers only once each turn.",
    )];
    admit(&mut engine);
    let them = BTreeMap::from([(
        "player".to_string(),
        TargetRef::Player {
            player_id: "player-1".to_string(),
        },
    )]);
    push_targeting_object(
        &mut engine,
        "player-0",
        "stack:spell",
        Some("Instant"),
        &them,
    );
    engine.enqueue_generic_became_target_triggers("stack:spell", &them);
    assert_eq!(
        triggers_from(&engine, "loki"),
        0,
        "a spell is not an ability"
    );
    push_targeting_object(&mut engine, "player-0", "stack:first", None, &them);
    engine.enqueue_generic_became_target_triggers("stack:first", &them);
    assert_eq!(triggers_from(&engine, "loki"), 1);
    push_targeting_object(&mut engine, "player-0", "stack:second", None, &them);
    engine.enqueue_generic_became_target_triggers("stack:second", &them);
    assert_eq!(triggers_from(&engine, "loki"), 1, "only once each turn");
}

/// Wild Defiance: an instant targeting a creature you control triggers it;
/// an Aura spell targeting it does not (the filtered targeting spell, CR
/// 109.3).
#[test]
fn a_filtered_targeting_spell_triggers_only_for_its_characteristics() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        parsed_card(
            "defiance",
            "player-0",
            "Wild Defiance",
            "Enchantment",
            "Whenever a creature you control becomes the target of an instant or sorcery spell, that creature gets +3/+3 until end of turn.",
        ),
        plain_card("bear", "player-0", "Creature \u{2014} Bear", "{1}{G}"),
    ];
    admit(&mut engine);
    let bear = BTreeMap::from([(
        "creature".to_string(),
        TargetRef::Permanent {
            instance_id: "bear".to_string(),
        },
    )]);
    push_targeting_object(
        &mut engine,
        "player-1",
        "stack:aura",
        Some("Enchantment \u{2014} Aura"),
        &bear,
    );
    engine.enqueue_generic_became_target_triggers("stack:aura", &bear);
    assert_eq!(triggers_from(&engine, "defiance"), 0);
    push_targeting_object(
        &mut engine,
        "player-1",
        "stack:bolt",
        Some("Instant"),
        &bear,
    );
    engine.enqueue_generic_became_target_triggers("stack:bolt", &bear);
    assert_eq!(triggers_from(&engine, "defiance"), 1);
}

/// Narset's Reversal: the copy is put on the stack under its controller
/// with the new-targets permission (CR 707.10c), and the original spell
/// returns to its owner's hand.
#[test]
fn narsets_reversal_copies_with_new_targets_then_returns_the_original() {
    let rule = parsed_rules(
        "Narset's Reversal",
        "Instant",
        "Copy target instant or sorcery spell, then return it to its owner's hand. You may choose new targets for the copy.",
    )
    .pop()
    .expect("a canonical rule");
    let copy = rule["effects"]
        .as_array()
        .expect("effects")
        .iter()
        .find(|effect| effect["kind"] == "copyStackItem")
        .expect("a copy instruction");
    assert_eq!(copy["mayChooseNewTargets"], json!(true));
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the spell declares its target")
        .to_string();
    let mut engine = test_engine(2);
    engine.state.stack.push(StackObject {
        id: "stack:bolt".to_string(),
        controller: "player-1".to_string(),
        card: plain_card("bolt", "player-1", "Instant", "{R}"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let reversal = StackObject {
        id: "stack:reversal".to_string(),
        controller: "player-0".to_string(),
        card: plain_card("reversal", "player-0", "Instant", "{U}{U}"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            target_id,
            TargetRef::StackObject {
                stack_id: "stack:bolt".to_string(),
            },
        )]),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &reversal,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the reversal resolves");
    assert!(
        engine
            .state
            .stack
            .iter()
            .all(|object| object.id != "stack:bolt"),
        "the original left the stack"
    );
    assert!(
        engine.state.players[1]
            .hand
            .iter()
            .any(|card| card.instance_id == "bolt"),
        "the original returned to its owner's hand"
    );
    let copy = engine.state.stack.last().expect("the copy is on the stack");
    assert_eq!(copy.controller, "player-0");
    assert_eq!(copy.card.flags.get("isSpellCopy"), Some(&true));
}
