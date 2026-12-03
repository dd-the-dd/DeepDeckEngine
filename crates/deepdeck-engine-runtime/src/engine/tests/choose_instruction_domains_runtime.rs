//! Runtime proof of the permanent choices the `choose` frame lowers for
//! `any number of QUERY` with a set constraint (CR 608.2d): the constraint
//! over the chosen set is enforced while the choice is made, the chooser's
//! unchosen permanents of the stated query are sacrificed afterwards
//! (Slaughter the Strong), and a random pick is the seeded engine's own,
//! replayable without a decision request. The IR is what
//! `effects::resolution_object_choice` lowers.
//!
//! It also proves the typed value domains (`effects::resolution_type_choice`):
//! an excluded creature type is never offered, a chosen card or land type
//! reads as the characteristic predicate it names, and a modal choice an
//! opponent makes (CR 700.2e) is that opponent's request while the
//! controller keeps the picked mode's other declarations.
use super::*;

/// Picks the last offered option (the largest legal selection) and records
/// every request.
#[derive(Default)]
struct LastChoice {
    requests: usize,
    offered: Vec<Vec<Vec<String>>>,
}

impl DecisionProvider for LastChoice {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.requests += 1;
        self.offered.push(
            request
                .options
                .iter()
                .map(|option| {
                    option
                        .decisions
                        .values()
                        .filter_map(Value::as_array)
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .collect(),
        );
        Ok(request.options.len().saturating_sub(1))
    }
}

fn controller() -> Value {
    json!({"kind": "controllerOf", "object": {"kind": "self"}})
}

fn creature() -> Value {
    json!({"kind": "cardTypeContains", "value": "Creature"})
}

fn definition(id: &str, type_line: &str, power: i32) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{0}".to_string(),
        power: Some(power.to_string()),
        toughness: Some("2".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

fn position(seed: u64) -> (GameEngine, StackObject) {
    let engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant", 0); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        seed,
    )
    .unwrap();
    let card = card_instance("player-0", &definition("source", "Sorcery", 0), 9999);
    let stack = StackObject {
        id: "choose-instruction-domains".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    (engine, stack)
}

fn add(engine: &mut GameEngine, player: usize, name: &str, power: i32) {
    let index = 1000 + engine.state.players[player].battlefield.len() + player * 100;
    let mut card = card_instance(
        &format!("player-{player}"),
        &definition(&format!("{name}-{player}"), "Creature", power),
        index,
    );
    card.controller = format!("player-{player}");
    engine.state.players[player].battlefield.push(card);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
}

/// `Choose any number of creatures you control with total power 4 or less,
/// then sacrifice all other creatures you control.`
fn keep_total_power_program() -> Value {
    json!([
        {"kind": "choosePermanents", "id": "effect0:choosePermanents", "player": controller(),
         "candidates": {"kind": "permanents", "where": creature(), "controller": controller()},
         "minimum": {"kind": "integer", "value": 0},
         "maximum": {"kind": "countPermanents", "allPlayers": true},
         "setConstraints": [{"kind": "totalAtMost", "property": "power",
            "value": {"kind": "integer", "value": 4}}]},
        {"kind": "bind", "id": "effect0:unchosenObjects",
         "value": {"kind": "setDifference",
            "left": {"kind": "eachPermanent", "where": creature(), "player": controller()},
            "right": {"kind": "decisionResult", "decisionId": "effect0:choosePermanents"}}},
        {"kind": "sacrificePermanents", "player": {"kind": "eachPlayer"},
         "objects": {"kind": "boundObjects", "binding": "effect0:unchosenObjects"}}
    ])
}

#[test]
fn a_total_power_constraint_is_enforced_while_the_permanents_are_chosen() {
    let (mut engine, stack) = position(2024);
    add(&mut engine, 0, "bear", 2);
    add(&mut engine, 0, "ogre", 3);
    add(&mut engine, 0, "elf", 1);
    add(&mut engine, 0, "giant", 5);
    add(&mut engine, 1, "wolf", 4);
    let program = keep_total_power_program();
    assert!(
        program.as_array().unwrap().iter().all(effect_supported),
        "{program:#}"
    );
    let mut provider = LastChoice::default();
    engine
        .execute_effects(
            &program,
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut provider,
        )
        .expect("the lowered program executes");
    assert_eq!(provider.requests, 1);
    // Every offered selection satisfies the total; the 5-power creature is
    // in none of them.
    let power = |id: &str| match id {
        id if id.contains("bear") => 2,
        id if id.contains("ogre") => 3,
        id if id.contains("elf") => 1,
        _ => 5,
    };
    for selection in &provider.offered[0] {
        let total: i32 = selection.iter().map(|id| power(id)).sum();
        assert!(total <= 4, "{selection:?}");
    }
    let kept: i32 = engine.state.players[0]
        .battlefield
        .iter()
        .map(|card| engine.current_power(card))
        .sum();
    assert!(kept <= 4, "kept power {kept}");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.definition.name.contains("giant"))
    );
    // The other player's creature was never a candidate nor sacrificed.
    assert_eq!(engine.state.players[1].battlefield.len(), 1);
}

#[test]
fn a_random_permanent_pick_is_replayable_under_the_seeded_engine() {
    let pick = |seed: u64| {
        let (mut engine, stack) = position(seed);
        for (name, power) in [("bear", 2), ("ogre", 3), ("elf", 1), ("giant", 5)] {
            add(&mut engine, 0, name, power);
        }
        let program = json!([
            {"kind": "choosePermanents", "id": "effect0:choosePermanents", "player": controller(),
             "candidates": {"kind": "permanents", "where": creature(), "controller": controller()},
             "minimum": {"kind": "integer", "value": 1}, "maximum": {"kind": "integer", "value": 1},
             "selection": {"kind": "random"}}
        ]);
        let mut provider = LastChoice::default();
        let mut decisions = BTreeMap::new();
        engine
            .execute_effects(
                &program,
                &stack,
                &mut BTreeMap::new(),
                &mut decisions,
                &mut provider,
            )
            .expect("the random pick executes");
        assert_eq!(provider.requests, 0, "the game picks, not a player");
        decisions
            .get("effect0:choosePermanents")
            .cloned()
            .expect("the pick is recorded")
    };
    assert_eq!(pick(7), pick(7));
}

#[test]
fn a_random_pick_with_a_set_constraint_is_refused() {
    let effect = json!({"kind": "choosePermanents", "id": "effect0:choosePermanents",
        "player": controller(),
        "candidates": {"kind": "permanents", "where": creature()},
        "minimum": {"kind": "integer", "value": 1}, "maximum": {"kind": "integer", "value": 1},
        "selection": {"kind": "random"},
        "setConstraints": [{"kind": "distinctValues", "property": "power"}]});
    assert!(!effect_supported(&effect));
}

/// Records who was asked what, and picks `pick` (clamped).
struct AskedProvider {
    pick: usize,
    asked: Vec<(String, String, usize)>,
}

impl DecisionProvider for AskedProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.asked.push((
            request.id.clone(),
            request.player_id.clone(),
            request.options.len(),
        ));
        Ok(self.pick.min(request.options.len().saturating_sub(1)))
    }
}

/// `Choose a creature type other than Wall.`: the excluded type is removed
/// from the offered values, every other registry type stays.
#[test]
fn an_excluded_creature_type_is_never_offered() {
    let offered = |excluded: Option<Value>| {
        let (mut engine, stack) = position(11);
        let mut choice = json!({"kind": "chooseCreatureType", "id": "resolutionCreatureType",
            "player": controller()});
        if let Some(excluded) = excluded {
            choice["excludedOptions"] = excluded;
        }
        assert!(effect_supported(&choice), "{choice:#}");
        let mut provider = AskedProvider {
            pick: 0,
            asked: Vec::new(),
        };
        let mut decisions = BTreeMap::new();
        engine
            .execute_effects(
                &json!([choice]),
                &stack,
                &mut BTreeMap::new(),
                &mut decisions,
                &mut provider,
            )
            .expect("the creature-type choice executes");
        let chosen = decisions["resolutionCreatureType"].clone();
        (provider.asked[0].2, chosen)
    };
    let (all, _) = offered(None);
    let (narrowed, chosen) = offered(Some(json!(["Wall"])));
    assert_eq!(narrowed + 1, all);
    assert_ne!(chosen, json!(["Wall"]));
    // An exclusion that names no creature type is refused, not ignored.
    assert!(!effect_supported(&json!({"kind": "chooseCreatureType",
        "id": "resolutionCreatureType", "player": controller(),
        "excludedOptions": ["Blue"]})));
}

/// `of the chosen type` after `choose a card type` / `choose a land type`:
/// the reference reads as the characteristic predicate of the chosen value.
#[test]
fn a_chosen_card_or_land_type_reads_as_its_characteristic_predicate() {
    let (engine, _) = position(3);
    let decisions = BTreeMap::from([
        ("resolutionCardType".to_string(), json!(["Enchantment"])),
        ("resolutionLandType".to_string(), json!(["Desert"])),
    ]);
    let effect = json!({"kind": "moveCards",
        "where": {"kind": "and", "operands": [
            {"kind": "chosenCardType", "decisionId": "resolutionCardType"},
            {"kind": "chosenLandType", "decisionId": "resolutionLandType"}]}});
    let read = engine.materialize_resolution_choices(&effect, &decisions);
    assert_eq!(
        read["where"]["operands"][0],
        json!({"kind": "cardTypeContains", "value": "Enchantment"})
    );
    assert_eq!(
        read["where"]["operands"][1],
        json!({"kind": "subtypeContains", "value": "Desert"})
    );
    let choice = json!({"kind": "chooseOption", "id": "resolutionCardType",
        "player": controller(), "options": ["Artifact", "Creature", "Land"]});
    assert!(effect_supported(&choice));
}

/// `An opponent chooses one —` on a triggered ability (CR 700.2e): the
/// opponent is asked for the mode selection; every declaration of the
/// picked mode stays for the controller, whose other choices they are.
#[test]
fn an_opponent_makes_the_modal_choice_and_the_controller_the_rest() {
    let (mut engine, stack) = position(5);
    let rule = json!({
        "kind": "triggeredAbility",
        "source": {"kind": "self"},
        "event": {"kind": "beginningOfStep", "step": "upkeep", "player": {"kind": "you"}},
        "declaration": {"kind": "castingDeclaration", "decisions": [{
            "id": "chosenModes", "kind": "chooseModes", "minimum": 1, "maximum": 1,
            "options": ["mode1", "mode2"], "allowRepeated": false,
            "chooser": {"kind": "anOpponent"}}]},
        "effects": [],
    });
    assert!(super::super::target_chooser::rule_choice_attributes_supported(&rule));
    let mut spell = rule.clone();
    spell["kind"] = json!("spellAbility");
    assert!(!super::super::target_chooser::rule_choice_attributes_supported(&spell));
    // Two declarations per mode: the mode's other choices.
    let declarations = ["mode1", "mode1", "mode2", "mode2"]
        .iter()
        .enumerate()
        .map(|(index, mode)| CastingDeclaration {
            decisions: BTreeMap::from([
                ("chosenModes".to_string(), json!([mode])),
                ("other".to_string(), json!(index)),
            ]),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
        })
        .collect::<Vec<_>>();
    let mut provider = AskedProvider {
        pick: 1,
        asked: Vec::new(),
    };
    let (chooser, kept) = engine
        .settle_trigger_choosers(&mut provider, &rule, &stack, declarations)
        .expect("the delegated mode choice settles");
    assert_eq!(provider.asked.len(), 1);
    let (id, player, options) = &provider.asked[0];
    assert!(id.starts_with("modeChooser:"), "{id}");
    assert_eq!(player, "player-1");
    assert_eq!(*options, 2, "one option per distinct mode selection");
    assert_eq!(chooser, None, "the controller makes the remaining choices");
    assert_eq!(kept.len(), 2);
    assert!(
        kept.iter()
            .all(|declaration| declaration.decisions["chosenModes"] == json!(["mode2"]))
    );
}
