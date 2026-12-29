//! Runtime proofs of the site-card primitives of batch B3, each from the
//! production compiler's output for real Oracle text:
//! - a token copy of the permanent a sacrifice cost paid with reads its
//!   copiable values as it last existed (CR 608.2h, 707.2);
//! - `the same name as that spell` in a cost amount names the spell whose
//!   total cost is being determined (CR 201.2, 601.2f);
//! - a Tiered spell charges exactly the chosen mode's cost (CR 702.183a).
use super::*;

struct FirstOption;
impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("canonical rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    rules
}

fn parsed_definition(id: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let mut definition = test_definition(id, type_line);
    definition.name = id.to_string();
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed_rules(id, type_line, mana_cost, oracle);
    definition
}

/// The mana value of a determined total cost.
fn total(costs: &[String]) -> i32 {
    costs
        .iter()
        .flat_map(|cost| cost.split('}'))
        .filter_map(|symbol| symbol.strip_prefix('{'))
        .map(|symbol| symbol.parse::<i32>().unwrap_or(1))
        .sum()
}

const CLEAVER_SKAAB: &str = "{3}, {T}, Sacrifice another Zombie: Create two tokens that are copies of the sacrificed creature.";

/// Cleaver Skaab sacrificing `victim`: the two tokens copy the sacrificed
/// Zombie although it is in the graveyard when the ability resolves.
#[test]
fn copies_of_the_sacrificed_creature_use_its_last_known_copiable_values() {
    let rule = parsed_rules(
        "Cleaver Skaab",
        "Creature — Zombie Horror",
        "{3}{U}",
        CLEAVER_SKAAB,
    )
    .remove(0);
    let sacrifice = rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|cost| value_kind(cost) == Some("sacrificePermanent"))
        .expect("a sacrifice cost");
    assert_eq!(sacrifice["bindObjectAs"], "sacrificedPermanentObject");

    let mut engine = test_engine(2);
    let mut skaab_definition = test_definition("cleaver-skaab", "Creature — Zombie Horror");
    skaab_definition.rules = vec![rule.clone()];
    let skaab = test_instance("cleaver-skaab", skaab_definition, "player-0");
    let mut victim_definition = test_definition("Gravecrawler Probe", "Creature — Zombie");
    victim_definition.name = "Gravecrawler Probe".to_string();
    victim_definition.power = Some("2".to_string());
    victim_definition.toughness = Some("1".to_string());
    let victim = test_instance("victim", victim_definition, "player-0");
    engine.state.players[0].battlefield = vec![skaab.clone(), victim];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");

    let targets = BTreeMap::from([(
        sacrifice["permanent"]["id"].as_str().unwrap().to_string(),
        TargetRef::Permanent {
            instance_id: "victim".to_string(),
        },
    )]);
    let mut stack = StackObject {
        id: "stack:skaab".to_string(),
        controller: "player-0".to_string(),
        card: skaab,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine.record_cost_paid_objects(&rule["costs"], &targets, &mut stack.decisions);
    assert!(stack.decisions.contains_key("sacrificedPermanentObject"));
    engine
        .move_permanent_to_graveyard("victim", "sacrificed")
        .expect("the sacrifice");

    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut FirstOption,
    )
    .expect("the compiled program executes");
    let copies = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| {
            permanent.definition.is_token && permanent.definition.name == "Gravecrawler Probe"
        })
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 2);
    assert!(
        copies
            .iter()
            .all(|copy| copy.definition.type_line.contains("Zombie"))
    );
}

/// Without the record its sacrifice cost writes, the copy is refused, never
/// read from another object.
#[test]
fn a_sacrificed_creature_copy_without_its_record_creates_nothing() {
    let rule = parsed_rules(
        "Cleaver Skaab",
        "Creature — Zombie Horror",
        "{3}{U}",
        CLEAVER_SKAAB,
    )
    .remove(0);
    let mut engine = test_engine(2);
    let skaab = test_instance(
        "cleaver-skaab",
        test_definition("cleaver-skaab", "Creature — Zombie Horror"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![skaab.clone()];
    let stack = StackObject {
        id: "stack:skaab".to_string(),
        controller: "player-0".to_string(),
        card: skaab,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let _ = execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut FirstOption,
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .all(|permanent| !permanent.definition.is_token)
    );
}

const LOCKET: &str = "Spells you cast cost {1} less to cast for each card with the same name as that spell in your graveyard.";

/// Locket of Yesterdays reduces each spell by the cards of its own name in
/// its caster's graveyard; another name or another graveyard does not count.
#[test]
fn locket_counts_graveyard_cards_named_like_the_spell_being_cast() {
    let locket = parsed_definition("Locket of Yesterdays", "Artifact", "{1}", LOCKET);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![test_instance("locket", locket, "player-0")];
    let mut spell = test_definition("Lightning Probe", "Instant");
    spell.name = "Lightning Probe".to_string();
    spell.mana_cost = "{3}{R}".to_string();
    // The spell is cast from its owner's hand: the count compares it with
    // other cards, so the cost query needs the cast card's identity.
    engine.state.players[0].hand = vec![test_instance("cast", spell.clone(), "player-0")];
    let cost = |engine: &mut GameEngine| {
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let cast = engine.state.players[0].hand[0].clone();
        engine
            .checked_casting_mana_costs(&spell, "player-0", &BTreeMap::new(), Some(&cast))
            .expect("the costed spell's name is read")
    };
    assert_eq!(total(&cost(&mut engine)), 4);
    let mut other = test_definition("Other Probe", "Instant");
    other.name = "Other Probe".to_string();
    engine.state.players[0].graveyard = vec![
        test_instance("copy-1", spell.clone(), "player-0"),
        test_instance("copy-2", spell.clone(), "player-0"),
        test_instance("other", other, "player-0"),
    ];
    engine.state.players[1].graveyard =
        vec![test_instance("opponent-copy", spell.clone(), "player-1")];
    assert_eq!(total(&cost(&mut engine)), 2);
}

const FIRE_MAGIC: &str = "Tiered (Choose one additional cost.)\n• Fire — {0} — Fire Magic deals 1 damage to each creature.\n• Fira — {2} — Fire Magic deals 2 damage to each creature.\n• Firaga — {5} — Fire Magic deals 3 damage to each creature.";

/// Fire Magic's total cost is its mana cost plus the chosen tier's cost.
#[test]
fn a_tiered_spell_charges_only_the_chosen_modes_cost() {
    let fire_magic = parsed_definition("Fire Magic", "Instant", "{R}", FIRE_MAGIC);
    let engine = test_engine(2);
    for (mode, expected) in [("mode1", 1), ("mode2", 3), ("mode3", 6)] {
        let decisions = BTreeMap::from([("chosenModes".to_string(), json!([mode]))]);
        assert_eq!(
            total(&engine.casting_mana_costs(&fire_magic, "player-0", &decisions)),
            expected,
            "{mode}",
        );
    }
}

const TRUSTY_BOOMERANG: &str = "Equipped creature has \"{1}, {T}: Tap target creature. Return Trusty Boomerang to its owner's hand.\"\nEquip {1}";

/// The granting-source reference: the quote compiled for Trusty Boomerang
/// names the Equipment, and the runtime returns the grant's recorded
/// grantor, never the creature activating the ability (CR 113.2c, 201.5).
#[test]
fn a_granted_quote_returns_its_granting_equipment() {
    let rules = parsed_rules(
        "Trusty Boomerang",
        "Artifact — Equipment",
        "{1}",
        TRUSTY_BOOMERANG,
    );
    let serialized = serde_json::to_string(&rules).unwrap();
    assert!(serialized.contains("\"grantingSource\""), "{serialized}");

    let run = |grantor_on_battlefield: bool| {
        let mut engine = test_engine(2);
        let creature = test_instance(
            "bearer",
            test_definition("bearer", "Creature — Human"),
            "player-0",
        );
        let boomerang = test_instance(
            "boomerang",
            test_definition("boomerang", "Artifact — Equipment"),
            "player-0",
        );
        engine.state.players[0].battlefield = vec![creature.clone()];
        if grantor_on_battlefield {
            engine.state.players[0].battlefield.push(boomerang);
        }
        let effects = json!([
            { "kind": "returnToOwnersHand", "object": { "kind": "grantingSource" } }
        ]);
        let stack = StackObject {
            id: "stack:granted".to_string(),
            controller: "player-0".to_string(),
            card: creature,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(json!({
                "kind": "activatedAbility",
                "effects": effects.clone(),
                "grantedByInstanceId": "boomerang",
            })),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        };
        execute_effects_at_resolution_start(
            &mut engine,
            &effects,
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut FirstOption,
        )
        .expect("the return executes");
        engine
    };
    let engine = run(true);
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "boomerang")
    );
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|permanent| permanent.instance_id == "bearer"),
        "the creature that activated the ability stays",
    );
    // The grantor already left: nothing else is returned in its place.
    let engine = run(false);
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|permanent| permanent.instance_id == "bearer")
    );
}
