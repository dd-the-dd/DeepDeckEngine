//! Protection and `hexproof from` qualities compiled from real Oracle text
//! and evaluated by the one shared quality matcher (CR 702.16a-e, 702.11d):
//! a subtype quality against a blocker, a color-count quality against a
//! targeting spell, a chosen color stored as an Aura entered against a
//! damage source, a color chosen while a grant resolves against an attached
//! Aura, and the protected object's own colors.
use super::*;

/// The executable rules the Oracle compiler produces for one card.
fn compiled_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("protection-quality-runtime-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("runtime parser thread starts")
        .join()
        .expect("runtime parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.diagnostics
    );
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical ability has a rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{oracle}: {rules:#?}");
    rules
}

fn permanent_with(
    id: &str,
    type_line: &str,
    mana_cost: &str,
    rules: Vec<Value>,
    controller: &str,
) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    definition.rules = rules;
    test_instance(id, definition, controller)
}

fn engine_with(battlefields: [Vec<CardInstance>; 2]) -> GameEngine {
    let mut engine = test_engine(2);
    let [first, second] = battlefields;
    engine.state.players[0].battlefield = first;
    engine.state.players[1].battlefield = second;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn find<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
        .expect("permanent")
}

fn damage(engine: &mut GameEngine, target: &str, amount: i32, source: &str) {
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: target.to_string(),
            },
            amount,
            source,
        )
        .expect("damage resolves");
}

/// Picks the resolution option whose single value is the requested word.
struct ChooseWord(&'static str);

impl DecisionProvider for ChooseWord {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| {
                action.decisions.values().any(|value| {
                    value.as_str() == Some(self.0)
                        || value.as_array().is_some_and(|values| {
                            values.first().and_then(Value::as_str) == Some(self.0)
                        })
                })
            })
            .ok_or_else(|| EngineError::new("the requested resolution option is offered"))
    }
}

/// A targeted creature spell of the given colors, cast by `controller`.
fn targeting_spell(id: &str, mana_cost: &str) -> CardDefinition {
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
                "candidates": {
                    "kind": "permanents",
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

/// Foothill Guide: a Goblin can't block it (CR 702.16f); another creature
/// can, and so can a Goblin once the quality no longer matches.
#[test]
fn subtype_quality_prohibits_matching_blockers() {
    let guide = permanent_with(
        "guide",
        "Creature - Human Cleric",
        "{W}",
        compiled_rules(
            "Foothill Guide",
            "Creature — Human Cleric",
            "Protection from Goblins",
        ),
        "player-0",
    );
    let goblin = permanent_with(
        "goblin",
        "Creature - Goblin Warrior",
        "{R}",
        Vec::new(),
        "player-1",
    );
    let elf = permanent_with(
        "elf",
        "Creature - Elf Warrior",
        "{G}",
        Vec::new(),
        "player-1",
    );
    let engine = engine_with([vec![guide], vec![goblin, elf]]);

    let guide = find(&engine, "guide");
    assert!(!engine.can_block(find(&engine, "goblin"), guide));
    assert!(engine.can_block(find(&engine, "elf"), guide));
}

/// Sphinx of the Guildpact: opponents' monocolored spells can't target it
/// (CR 702.11d); a multicolored spell and its controller's own spell can.
#[test]
fn monocolored_hexproof_from_rejects_only_opposing_monocolored_targeting() {
    let sphinx = permanent_with(
        "sphinx",
        "Artifact Creature - Sphinx",
        "{7}",
        compiled_rules(
            "Sphinx of the Guildpact",
            "Artifact Creature — Sphinx",
            "Hexproof from monocolored (This creature can't be the target of monocolored spells or abilities your opponents control.)",
        ),
        "player-0",
    );
    let engine = engine_with([vec![sphinx], Vec::new()]);

    let declarations = |spell: &CardDefinition, player: &str| {
        engine
            .declarations_for_card(spell, player)
            .expect("declarations evaluate")
            .len()
    };
    assert_eq!(
        declarations(&targeting_spell("mono-red", "{1}{R}"), "player-1"),
        0
    );
    assert_eq!(
        declarations(&targeting_spell("gold", "{R}{G}"), "player-1"),
        1
    );
    assert_eq!(
        declarations(&targeting_spell("own-red", "{1}{R}"), "player-0"),
        1
    );
}

/// Flickering Ward: the color chosen as the Aura entered is bound into its
/// protection (CR 614.12); damage from a source of that color is prevented,
/// damage from another source is dealt, and the Aura spares itself.
#[test]
fn entry_chosen_color_prevents_damage_from_that_color() {
    let mut ward_definition = test_definition("ward", "Enchantment - Aura");
    ward_definition.mana_cost = "{W}".to_string();
    ward_definition.rules = compiled_rules(
        "Flickering Ward",
        "Enchantment — Aura",
        "Enchant creature\nAs this Aura enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove this Aura.",
    );
    stored_choice_binding::bind_stored_choice(&mut ward_definition, "chosenColor", "R");
    let mut ward = test_instance("ward", ward_definition, "player-0");
    ward.attached_to = Some("bear".to_string());
    let bear = permanent_with("bear", "Creature - Bear", "{1}{G}", Vec::new(), "player-0");
    let red = permanent_with("red", "Creature - Goblin", "{R}", Vec::new(), "player-1");
    let black = permanent_with("black", "Creature - Zombie", "{B}", Vec::new(), "player-1");
    let mut engine = engine_with([vec![bear, ward], vec![red, black]]);

    damage(&mut engine, "bear", 1, "red");
    assert_eq!(find(&engine, "bear").damage_marked, 0);
    damage(&mut engine, "bear", 1, "black");
    assert_eq!(find(&engine, "bear").damage_marked, 1);
    assert!(engine.illegally_attached_auras().is_empty());
}

/// Stave Off: the color chosen while the grant resolves (CR 608.2d) becomes
/// the granted protection; a white Aura attached to the creature is then
/// illegally attached (CR 303.4d, 704.5m), and a red choice leaves it.
#[test]
fn resolution_chosen_color_grant_removes_a_matching_aura() {
    let rules = compiled_rules(
        "Stave Off",
        "Instant",
        "Target creature gains protection from the color of your choice until end of turn.",
    );
    let rule = rules[0].clone();
    assert_eq!(rule["effects"][0]["kind"], "chooseColor");
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the grant declares its target")
        .to_string();
    for (chosen, aura_removed) in [("white", true), ("red", false)] {
        let mut aura_definition = test_definition("pacifism", "Enchantment - Aura");
        aura_definition.mana_cost = "{1}{W}".to_string();
        aura_definition.rules =
            compiled_rules("Pacifism", "Enchantment — Aura", "Enchant creature");
        let mut aura = test_instance("pacifism", aura_definition, "player-1");
        aura.attached_to = Some("bear".to_string());
        let bear = permanent_with("bear", "Creature - Bear", "{1}{G}", Vec::new(), "player-0");
        let mut engine = engine_with([vec![bear], vec![aura]]);
        assert!(engine.illegally_attached_auras().is_empty());

        let stack_object = StackObject {
            id: "stack:stave-off".to_string(),
            controller: "player-0".to_string(),
            card: test_instance(
                "stave-off",
                test_definition("stave-off", "Instant"),
                "player-0",
            ),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("spellAbility".to_string()),
            ability_rule: Some(rule.clone()),
            decisions: BTreeMap::new(),
            targets: BTreeMap::from([(
                target_id.clone(),
                TargetRef::Permanent {
                    instance_id: "bear".to_string(),
                },
            )]),
        };
        engine
            .execute_effects(
                &rule["effects"],
                &stack_object,
                &mut BTreeMap::new(),
                &mut BTreeMap::new(),
                &mut ChooseWord(chosen),
            )
            .expect("the grant resolves with its color choice");

        assert_eq!(
            engine.illegally_attached_auras() == vec!["pacifism".to_string()],
            aura_removed,
            "{chosen}"
        );
    }
}

/// Mother of Runes: the color chosen while the grant resolves (CR 608.2d)
/// is the protection's quality (CR 702.16e). Damage from a source of the
/// chosen color is prevented; damage from another color is dealt, and a
/// different choice protects from that color instead.
#[test]
fn resolution_chosen_color_grant_prevents_damage_from_that_color() {
    let rules = compiled_rules(
        "Mother of Runes",
        "Creature — Human Cleric",
        "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
    );
    let rule = rules[0].clone();
    assert_eq!(rule["kind"], "activatedAbility");
    assert_eq!(rule["effects"][0]["kind"], "chooseColor");
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("the grant declares its target")
        .to_string();
    for (chosen, prevented, dealt) in [("red", "red", "black"), ("black", "black", "red")] {
        let bear = permanent_with("bear", "Creature - Bear", "{1}{G}", Vec::new(), "player-0");
        let red = permanent_with("red", "Creature - Goblin", "{R}", Vec::new(), "player-1");
        let black = permanent_with("black", "Creature - Zombie", "{B}", Vec::new(), "player-1");
        let mut engine = engine_with([vec![bear], vec![red, black]]);
        let stack_object = StackObject {
            id: "stack:mother-of-runes".to_string(),
            controller: "player-0".to_string(),
            card: test_instance(
                "mother-of-runes",
                test_definition("mother-of-runes", "Creature - Human Cleric"),
                "player-0",
            ),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(rule.clone()),
            decisions: BTreeMap::new(),
            targets: BTreeMap::from([(
                target_id.clone(),
                TargetRef::Permanent {
                    instance_id: "bear".to_string(),
                },
            )]),
        };
        engine
            .execute_effects(
                &rule["effects"],
                &stack_object,
                &mut BTreeMap::new(),
                &mut BTreeMap::new(),
                &mut ChooseWord(chosen),
            )
            .expect("the grant resolves with its color choice");

        damage(&mut engine, "bear", 1, prevented);
        assert_eq!(find(&engine, "bear").damage_marked, 0, "{chosen}");
        damage(&mut engine, "bear", 1, dealt);
        assert_eq!(find(&engine, "bear").damage_marked, 1, "{chosen}");
    }
}

/// Earnest Fellowship: each creature has protection from each of its own
/// colors; a red creature is protected from a red source, not a green one.
#[test]
fn protected_object_colors_quality_reads_the_protected_creature() {
    let fellowship = permanent_with(
        "fellowship",
        "Enchantment",
        "{1}{W}",
        compiled_rules(
            "Earnest Fellowship",
            "Enchantment",
            "Each creature has protection from each of its colors.",
        ),
        "player-0",
    );
    let red_bear = permanent_with(
        "red-bear",
        "Creature - Bear",
        "{1}{R}",
        Vec::new(),
        "player-0",
    );
    let red = permanent_with("red", "Creature - Goblin", "{R}", Vec::new(), "player-1");
    let green = permanent_with("green", "Creature - Elf", "{G}", Vec::new(), "player-1");
    let mut engine = engine_with([vec![fellowship, red_bear], vec![red, green]]);

    damage(&mut engine, "red-bear", 1, "red");
    assert_eq!(find(&engine, "red-bear").damage_marked, 0);
    damage(&mut engine, "red-bear", 1, "green");
    assert_eq!(find(&engine, "red-bear").damage_marked, 1);
}

/// The shared matcher refuses a quality it cannot evaluate instead of
/// reading it as no protection: a `the color of your choice` marker left
/// outside a resolving grant and a counter predicate.
#[test]
fn unsupported_qualities_are_refused_by_the_validator() {
    assert!(protection_qualities_supported(&json!([
        "white",
        { "kind": "subtypeContains", "value": "Goblin" },
        { "kind": "chosenColor", "decisionId": "chosenColor" },
        { "kind": "sharesColorWithProtected" },
    ])));
    assert!(!protection_qualities_supported(&json!([
        { "kind": "resolutionColorChoice" }
    ])));
    assert!(!protection_qualities_supported(
        &json!([{ "kind": "hasCounter" }])
    ));
    assert!(!protection_qualities_supported(&json!([])));
}
