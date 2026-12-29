//! Runtime proofs of two site-deck grammar concepts, run from real Oracle
//! text through the parser:
//!
//! - a coordinated type choice read by ordinal (`Choose a land type and a
//!   basic land type. Each land of the first chosen type becomes the second
//!   chosen type until end of turn.`, CR 305.7, 608.2d): the first choice
//!   selects the affected lands, the second replaces their land subtypes;
//! - a partitive selection over a collected set (`for each opponent, choose
//!   a nonland permanent that player controls. Destroy one of them chosen at
//!   random.`, CR 608.2d): exactly one of the collected permanents is
//!   destroyed and the random pick asks no player;
//! - a counter action that records the countered ability's source (`If a
//!   permanent's ability is countered this way, activated abilities of that
//!   permanent can't be activated this turn.`, CR 113.7, 602.5): a spell
//!   records none.
use super::*;

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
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
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect()
}

/// Picks, for each request, the first option whose decisions name the next
/// wanted value; any request without a wanted value takes the first option.
struct Wanted {
    values: Vec<&'static str>,
    requests: usize,
}

impl DecisionProvider for Wanted {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.requests += 1;
        let Some(wanted) = self.values.first().copied() else {
            return Ok(0);
        };
        let found = request.options.iter().position(|option| {
            serde_json::to_string(&option.decisions)
                .is_ok_and(|text| text.contains(&format!("\"{wanted}\"")))
        });
        match found {
            Some(index) => {
                self.values.remove(0);
                Ok(index)
            }
            None => Err(EngineError::new(format!(
                "no option names {wanted}: {:?}",
                request.options
            ))),
        }
    }
}

fn stack_for(card: CardInstance, controller: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn put_permanent(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) {
    let owner = format!("player-{player}");
    let mut card = test_instance(id, test_definition(id, type_line), &owner);
    card.controller = owner;
    engine.state.players[player].battlefield.push(card);
}

fn has_subtype(engine: &GameEngine, id: &str, subtype: &str) -> bool {
    engine
        .permanent_matches_effective_filter_by_id(
            id,
            &json!({ "kind": "subtypeContains", "value": subtype }),
        )
        .expect("the permanent is on the battlefield")
}

const ORDINAL_LAND_TYPES: &str = "Choose a land type and a basic land type. Each land of the first chosen type becomes the second chosen type until end of turn.";

#[test]
fn the_first_chosen_land_type_selects_the_lands_the_second_one_replaces() {
    let rules = parsed_rules("Ordinal Terrain", "Sorcery", "{U}", ORDINAL_LAND_TYPES);
    let rule = rules.first().expect("one spell ability");
    assert!(rule_is_executable(rule), "{rule:#}");
    let text = rule.to_string();
    assert!(text.contains("resolutionLandType2"), "{text}");
    assert!(!text.contains("programChosenType#"), "{text}");

    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "my-forest", "Land — Forest");
    put_permanent(&mut engine, 1, "their-forest", "Land — Forest");
    put_permanent(&mut engine, 1, "their-plains", "Land — Plains");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let spell = test_instance(
        "ordinal-terrain",
        test_definition("ordinal-terrain", "Sorcery"),
        "player-0",
    );
    let stack = stack_for(spell, "player-0");
    let mut provider = Wanted {
        values: vec!["Forest", "Island"],
        requests: 0,
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the lowered program executes");
    assert!(provider.values.is_empty(), "both types were chosen");
    for forest in ["my-forest", "their-forest"] {
        assert!(has_subtype(&engine, forest, "Island"), "{forest}");
        assert!(!has_subtype(&engine, forest, "Forest"), "{forest}");
    }
    // A land of another type is not of the first chosen type.
    assert!(has_subtype(&engine, "their-plains", "Plains"));
    assert!(!has_subtype(&engine, "their-plains", "Island"));
}

const CHAOS_DEFILER: &str = "Trample\nBattle Cannon — When this creature enters or dies, for each opponent, choose a nonland permanent that player controls. Destroy one of them chosen at random.";

fn defiler_run() -> (usize, usize) {
    let rules = parsed_rules(
        "Chaos Defiler",
        "Artifact Creature — Demon Construct",
        "{3}{B}{R}",
        CHAOS_DEFILER,
    );
    let trigger = rules
        .iter()
        .find(|rule| rule.to_string().contains("partitiveSelection"))
        .expect("the Battle Cannon trigger");
    assert!(rule_is_executable(trigger), "{trigger:#}");

    let mut engine = test_engine(3);
    put_permanent(
        &mut engine,
        0,
        "defiler",
        "Artifact Creature — Demon Construct",
    );
    for player in 1..3 {
        put_permanent(
            &mut engine,
            player,
            &format!("bear-{player}"),
            "Creature — Bear",
        );
        put_permanent(&mut engine, player, &format!("rock-{player}"), "Artifact");
        put_permanent(
            &mut engine,
            player,
            &format!("land-{player}"),
            "Land — Swamp",
        );
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let source = engine.state.players[0].battlefield[0].clone();
    let mut stack = stack_for(source, "player-0");
    stack.ability_kind = Some("triggeredAbility".to_string());
    let mut provider = Wanted {
        values: Vec::new(),
        requests: 0,
    };
    engine
        .execute_effects(
            &trigger["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the lowered trigger executes");
    let destroyed = (1..3)
        .map(|player| engine.state.players[player].graveyard.len())
        .sum::<usize>();
    (destroyed, provider.requests)
}

#[test]
fn one_of_the_collected_permanents_is_destroyed_at_random() {
    let (destroyed, requests) = defiler_run();
    assert_eq!(destroyed, 1, "exactly one collected permanent is destroyed");
    // One choice per opponent; the random member is picked without asking.
    assert_eq!(requests, 2);
}

const TRICKBIND: &str = "Split second (As long as this spell is on the stack, players can't cast spells or activate abilities that aren't mana abilities.)\nCounter target activated or triggered ability. If a permanent's ability is countered this way, activated abilities of that permanent can't be activated this turn. (Mana abilities can't be targeted.)";

/// The first value of `kind` anywhere in `value`, depth first.
fn find_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    if value["kind"].as_str() == Some(kind) {
        return Some(value);
    }
    match value {
        Value::Object(fields) => fields.values().find_map(|child| find_kind(child, kind)),
        Value::Array(items) => items.iter().find_map(|child| find_kind(child, kind)),
        _ => None,
    }
}

/// Resolves Trickbind against `countered` (an ability of `relic`, or a
/// spell) and reports whether `relic` got the activation prohibition.
fn trickbind_against(ability_kind: &str) -> (bool, bool) {
    let rules = parsed_rules("Trickbind", "Instant", "{1}{U}", TRICKBIND);
    let spell = rules
        .iter()
        .find(|rule| rule.to_string().contains("counterStackObject"))
        .expect("the counter spell ability");
    assert!(rule_is_executable(spell), "{spell:#}");
    let counter = find_kind(spell, "counterStackObject").expect("the counter action");
    assert!(counter["bind"].is_string(), "{counter:#}");
    let target_id = counter["object"]["id"]
        .as_str()
        .expect("a declared stack-object target")
        .to_string();

    let mut engine = test_engine(2);
    put_permanent(&mut engine, 1, "relic", "Artifact");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let relic = engine.state.players[1].battlefield[0].clone();
    engine.state.stack.push(StackObject {
        id: "relic-ability".to_string(),
        controller: "player-1".to_string(),
        card: relic,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let card = test_instance(
        "trickbind",
        test_definition("trickbind", "Instant"),
        "player-0",
    );
    let mut stack = stack_for(card, "player-0");
    stack.targets.insert(
        target_id,
        TargetRef::StackObject {
            stack_id: "relic-ability".to_string(),
        },
    );
    let mut provider = Wanted {
        values: Vec::new(),
        requests: 0,
    };
    engine
        .execute_effects(
            &spell["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the lowered spell executes");
    let countered = !engine
        .state
        .stack
        .iter()
        .any(|object| object.id == "relic-ability");
    let prohibited = engine.state.rule_modifiers.iter().any(|modifier| {
        modifier["kind"] == "temporaryActivationProhibition"
            && modifier["cardInstanceId"] == "relic"
    });
    (countered, prohibited)
}

#[test]
fn a_countered_permanent_ability_locks_that_permanents_activations_this_turn() {
    assert_eq!(trickbind_against("activatedAbility"), (true, true));
    assert_eq!(trickbind_against("triggeredAbility"), (true, true));
}

#[test]
fn a_countered_spell_records_no_permanent_and_locks_nothing() {
    // A spell is not a permanent's ability (CR 113.7): the condition is false.
    let (_, prohibited) = trickbind_against("spellAbility");
    assert!(!prohibited);
}
