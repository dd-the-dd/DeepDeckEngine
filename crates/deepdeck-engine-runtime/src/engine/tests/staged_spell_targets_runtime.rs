//! Multi-object target slots chosen while casting (CR 601.2b-c): a modal X
//! spell's legal actions announce its modes and X; the objects of an `up to
//! X target cards` slot are chosen when the cast is applied, before its total
//! cost is determined (601.2f), through the decision provider.
use super::*;
use std::time::Instant;

const KOZILEK_ORACLE: &str = "Choose two \u{2014}\n\u{2022} Target player creates X 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\n\u{2022} Target player scries X, then draws a card.\n\u{2022} Exile target creature with mana value X or less.\n\u{2022} Exile up to X target cards from graveyards.";

/// The parsed id of the `up to X target cards from graveyards` slot.
const GRAVEYARD_SLOT: &str = "mode4:targetCard";

/// Chooses fixed cards for a card selection and the first option otherwise;
/// records every card-selection request and the caster's floating mana then.
struct ChooseTargets {
    selected: Vec<String>,
    requests: Vec<EngineDecisionRequest>,
    floating_mana_at_request: Vec<usize>,
}

impl ChooseTargets {
    fn new(selected: &[&str]) -> Self {
        Self {
            selected: selected.iter().map(|id| id.to_string()).collect(),
            requests: Vec::new(),
            floating_mana_at_request: Vec::new(),
        }
    }
}

impl DecisionProvider for ChooseTargets {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        self.requests.push(request.clone());
        self.floating_mana_at_request
            .push(state.players[0].mana_pool.len());
        Ok(self.selected.clone())
    }
}

fn kozileks_command() -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Kozilek's Command".to_string(),
        type_line: "Kindred Instant \u{2014} Eldrazi".to_string(),
        mana_cost: Some("{X}{C}{C}".to_string()),
        oracle_text: Some(KOZILEK_ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{KOZILEK_ORACLE}");
    let mut definition = test_definition("kozileks-command", "Kindred Instant - Eldrazi");
    definition.name = "Kozilek's Command".to_string();
    definition.mana_cost = "{X}{C}{C}".to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance("kozileks-command", definition, "player-0")
}

fn mana_pool(symbols: &[&str]) -> Vec<FloatingMana> {
    symbols
        .iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect()
}

fn creature(id: &str, mana_cost: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Bear");
    definition.mana_cost = mana_cost.to_string();
    definition.power = Some("2".to_string());
    definition.toughness = Some("2".to_string());
    let mut card = test_instance(id, definition, owner);
    card.controller = owner.to_string();
    card
}

/// A main-phase engine: Kozilek's Command in hand, `mana` colorless mana
/// floating, the opponent's creatures with mana values 1, 2 and 3, and
/// `graveyard` cards split between both graveyards.
fn kozilek_engine(graveyard: usize, mana: usize) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = vec![kozileks_command()];
    engine.state.players[0].mana_pool = mana_pool(&vec!["C"; mana]);
    engine.state.players[1].battlefield = vec![
        creature("bear-one", "{G}", "player-1"),
        creature("bear-two", "{1}{G}", "player-1"),
        creature("bear-three", "{2}{G}", "player-1"),
    ];
    for index in 0..graveyard {
        let (player, owner) = if index % 2 == 0 {
            (0, "player-0")
        } else {
            (1, "player-1")
        };
        let id = format!("grave-{index}");
        engine.state.players[player].graveyard.push(test_instance(
            &id,
            test_definition(&id, if index % 3 == 0 { "Sorcery" } else { "Instant" }),
            owner,
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn kozilek_casts(engine: &GameEngine) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("kozileks-command")
        })
        .collect()
}

fn modes(action: &LegalAction) -> Vec<&str> {
    action.decisions["chosenModes"]
        .as_array()
        .expect("the modes are announced")
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

fn x_value(action: &LegalAction) -> i64 {
    action.decisions["xValue"].as_i64().expect("X is announced")
}

fn stages_graveyard_slot(action: &LegalAction) -> bool {
    action
        .decisions
        .get("stagedTargets")
        .is_some_and(|staged| staged.get(GRAVEYARD_SLOT) == Some(&Value::Bool(true)))
}

/// The cast announcing `chosen` modes and X = `x`, with the given player
/// target where a player mode is chosen.
fn kozilek_cast(engine: &GameEngine, chosen: &[&str], x: i64) -> LegalAction {
    kozilek_casts(engine)
        .into_iter()
        .find(|action| {
            modes(action) == chosen
                && x_value(action) == x
                && action.targets.values().all(|target| match target {
                    TargetRef::Player { player_id } => player_id == "player-0",
                    TargetRef::Permanent { instance_id } => instance_id == "bear-three",
                    _ => true,
                })
        })
        .unwrap_or_else(|| panic!("a cast with modes {chosen:?} and X = {x}"))
}

/// Legal actions announce modes, X and single targets; the `up to X target
/// cards` slot is staged, so the option count no longer depends on the
/// graveyard and X stays within the mana that can pay `{X}{C}{C}`.
/// Timings are printed for the report.
#[test]
fn kozileks_command_legal_actions_stage_the_graveyard_slot() {
    let mut counts = BTreeMap::new();
    for graveyard in [10_usize, 30] {
        for mana in [4_usize, 7, 10] {
            let engine = kozilek_engine(graveyard, mana);
            let started = Instant::now();
            let casts = kozilek_casts(&engine);
            let elapsed = started.elapsed();
            eprintln!(
                "[modal-x-bench] graveyard={graveyard} mana={mana} kozilekCastActions={} elapsedMs={:.1}",
                casts.len(),
                elapsed.as_secs_f64() * 1000.0
            );
            assert!(!casts.is_empty());
            for cast in &casts {
                let x = x_value(cast);
                assert!(
                    x + 2 <= mana as i64,
                    "X = {x} cannot be paid with {mana} mana"
                );
                assert!(
                    !cast.decisions.contains_key(GRAVEYARD_SLOT)
                        && !cast
                            .targets
                            .keys()
                            .any(|target_id| target_id.starts_with(GRAVEYARD_SLOT)),
                    "the graveyard targets are chosen while casting: {:?}",
                    cast.decisions
                );
                assert_eq!(
                    stages_graveyard_slot(cast),
                    modes(cast).contains(&"mode4"),
                    "only a cast choosing mode 4 stages its slot"
                );
                // The single-target creature slot is still announced, and
                // only for a creature with mana value X or less (CR 700.2).
                if modes(cast).contains(&"mode3") {
                    let TargetRef::Permanent { instance_id } =
                        &cast.targets["mode3:targetPermanent"]
                    else {
                        panic!("mode 3 targets a permanent");
                    };
                    let creature_value = match instance_id.as_str() {
                        "bear-one" => 1,
                        "bear-two" => 2,
                        _ => 3,
                    };
                    assert!(creature_value <= x);
                }
            }
            // Every mode pair is offered for every payable X once mode 3
            // has a target; X = 0 offers no mode 3 cast.
            let max_x = mana as i64 - 2;
            assert!(casts.iter().any(|cast| x_value(cast) == max_x));
            assert!(
                !casts
                    .iter()
                    .any(|cast| x_value(cast) == 0 && modes(cast).contains(&"mode3"))
            );
            counts.insert((graveyard, mana), casts.len());
        }
    }
    for mana in [4, 7, 10] {
        assert_eq!(
            counts[&(10, mana)],
            counts[&(30, mana)],
            "the graveyard size does not change the cast options"
        );
    }
}

/// Modes 3 and 4 with X = 3: the player chooses up to three graveyard cards
/// while casting, before any mana is spent; the stack records them as the
/// slot's targets and the spell exiles them and the creature.
#[test]
fn kozileks_command_chooses_graveyard_targets_while_casting() {
    let mut engine = kozilek_engine(6, 5);
    let cast = kozilek_cast(&engine, &["mode3", "mode4"], 3);
    assert!(stages_graveyard_slot(&cast));
    let chosen = ["grave-1", "grave-4"];
    let mut provider = ChooseTargets::new(&chosen);
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("the command is cast with the chosen targets");

    let [request] = provider.requests.as_slice() else {
        panic!("one target selection: {:?}", provider.requests);
    };
    assert_eq!(request.kind, DecisionKind::ResolutionChoice);
    let Some(DecisionChoice::CardSelection {
        decision_id,
        candidate_card_instance_ids,
        minimum,
        maximum,
        ..
    }) = &request.choice
    else {
        panic!("the slot asks for a card selection: {request:?}");
    };
    assert_eq!(decision_id, GRAVEYARD_SLOT);
    assert_eq!((*minimum, *maximum), (0, 3), "up to X targets");
    assert_eq!(
        candidate_card_instance_ids
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        (0..6)
            .map(|index| format!("grave-{index}"))
            .collect::<BTreeSet<_>>()
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        "cards in every graveyard"
    );
    assert_eq!(
        provider.floating_mana_at_request,
        vec![5],
        "targets are chosen before the total cost is paid (CR 601.2c, 601.2f)"
    );
    assert!(engine.state.players[0].mana_pool.is_empty());

    let spell = engine
        .state
        .stack
        .last()
        .expect("the command is on the stack");
    assert!(!spell.decisions.contains_key("stagedTargets"));
    assert_eq!(
        spell.decisions[GRAVEYARD_SLOT],
        json!([
            { "card": { "instanceId": "grave-1" } },
            { "card": { "instanceId": "grave-4" } },
        ])
    );
    assert_eq!(
        spell.targets.get("mode4:targetCard:0"),
        Some(&TargetRef::Card {
            instance_id: "grave-1".to_string()
        })
    );
    assert_eq!(
        spell.targets.get("mode4:targetCard:1"),
        Some(&TargetRef::Card {
            instance_id: "grave-4".to_string()
        })
    );

    engine
        .resolve_top_stack(&mut provider)
        .expect("the command resolves");
    let exiled = engine
        .state
        .players
        .iter()
        .flat_map(|player| player.exile.iter())
        .map(|card| card.instance_id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        exiled,
        BTreeSet::from(["bear-three", "grave-1", "grave-4"]),
        "the creature and exactly the chosen cards are exiled"
    );
}

/// `Up to X` admits no target at all, and a single target keeps the bare
/// slot id; a selection beyond X or outside the graveyards is rejected
/// before anything is paid.
#[test]
fn kozileks_command_up_to_x_bounds_the_staged_selection() {
    for (chosen, expected) in [
        (vec![], Ok(json!([]))),
        (
            vec!["grave-2"],
            Ok(json!([{ "card": { "instanceId": "grave-2" } }])),
        ),
        (vec!["grave-0", "grave-1", "grave-2"], Err("0..=2")),
        (vec!["bear-one"], Err("candidates")),
    ] {
        let mut engine = kozilek_engine(4, 4);
        let cast = kozilek_cast(&engine, &["mode2", "mode4"], 2);
        let mut provider = ChooseTargets::new(&chosen);
        let result = engine.apply_priority_action(&cast, &mut provider);
        match expected {
            Ok(selection) => {
                result.expect("a selection of 0..=X cards is legal");
                let spell = engine.state.stack.last().expect("the command is cast");
                assert_eq!(spell.decisions[GRAVEYARD_SLOT], selection);
                if chosen.len() == 1 {
                    assert!(spell.targets.contains_key(GRAVEYARD_SLOT));
                }
            }
            Err(message) => {
                let error = result.expect_err("the selection is illegal");
                assert!(
                    error.to_string().contains(message),
                    "chosen {chosen:?}: {error}"
                );
                assert_eq!(engine.state.players[0].mana_pool.len(), 4);
                assert!(engine.state.stack.is_empty());
                assert!(
                    engine.state.players[0]
                        .hand
                        .iter()
                        .any(|card| card.instance_id == "kozileks-command")
                );
            }
        }
    }
}

/// The legacy action shape that names the slot's targets is checked against
/// the same candidates and bounds and asks nothing.
#[test]
fn kozileks_command_accepts_an_action_naming_the_staged_targets() {
    for (named, legal) in [
        (json!([{ "card": { "instanceId": "grave-3" } }]), true),
        (
            json!([
                { "card": { "instanceId": "grave-0" } },
                { "card": { "instanceId": "grave-1" } },
                { "card": { "instanceId": "grave-2" } },
            ]),
            false,
        ),
    ] {
        let mut engine = kozilek_engine(4, 4);
        let mut cast = kozilek_cast(&engine, &["mode1", "mode4"], 2);
        cast.decisions
            .insert(GRAVEYARD_SLOT.to_string(), named.clone());
        let mut provider = ChooseTargets::new(&[]);
        let result = engine.apply_priority_action(&cast, &mut provider);
        assert!(provider.requests.is_empty());
        if legal {
            result.expect("the named targets are legal");
            assert_eq!(
                engine.state.stack.last().expect("cast").decisions[GRAVEYARD_SLOT],
                named
            );
        } else {
            assert!(result.is_err(), "three targets exceed X = 2");
            assert!(engine.state.stack.is_empty());
        }
    }
}

/// `Escape—{B}, Exile any number of other cards from your graveyard with
/// three or more card types among them`: one escape declaration when the
/// graveyard can pay it, none otherwise; the player chooses the cards while
/// paying and a selection missing the condition is refused.
#[test]
fn aggregate_escape_cards_are_chosen_while_paying() {
    fn escape_engine(fuel: &[(&str, &str)]) -> GameEngine {
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.active_player = 0;
        engine.state.priority_player = Some(0);
        engine.state.players[0].hand.clear();
        engine.state.players[0].mana_pool = mana_pool(&["B"]);
        let mut escaping = test_definition("escaping-card", "Creature - Horror");
        escaping.mana_cost = "{3}{B}".to_string();
        escaping.rules.push(json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": {
                "kind": "escape",
                "costs": [
                    { "kind": "payMana", "manaCost": "{B}" },
                    {
                        "kind": "exileGraveyardCards",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "where": null,
                        "excludeSource": true,
                        "quantity": { "kind": "anyNumber" },
                        "aggregateCondition": {
                            "kind": "distinctCardTypesAtLeast",
                            "count": { "kind": "integer", "value": 3 },
                        },
                        "decisionId": "escapeExileCards",
                    },
                ],
            },
        }));
        engine.state.players[0].graveyard =
            vec![test_instance("escaping-card", escaping, "player-0")];
        for (id, type_line) in fuel {
            engine.state.players[0].graveyard.push(test_instance(
                id,
                test_definition(id, type_line),
                "player-0",
            ));
        }
        engine
    }
    fn escapes(engine: &GameEngine) -> Vec<LegalAction> {
        engine
            .legal_priority_actions(0)
            .into_iter()
            .filter(|action| {
                action.card_instance_id.as_deref() == Some("escaping-card")
                    && action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
            })
            .collect()
    }

    let two_types = escape_engine(&[("instant-a", "Instant"), ("land-a", "Land")]);
    assert!(escapes(&two_types).is_empty(), "two card types cannot pay");

    let mut fuel = vec![
        ("creature-a", "Creature"),
        ("land-a", "Land"),
        ("artifact-a", "Artifact"),
    ];
    let instants = (0..20)
        .map(|index| format!("instant-{index}"))
        .collect::<Vec<_>>();
    fuel.extend(instants.iter().map(|id| (id.as_str(), "Instant")));
    for (chosen, legal) in [
        (vec!["instant-3", "creature-a", "land-a"], true),
        (vec!["instant-3", "instant-4", "land-a"], false),
    ] {
        let mut engine = escape_engine(&fuel);
        let candidates = escapes(&engine);
        let [escape] = candidates.as_slice() else {
            panic!(
                "one escape declaration, not one per subset: {}",
                candidates.len()
            );
        };
        assert_eq!(escape.decisions["escapeExileCardsDeferred"], json!(true));
        assert!(!escape.decisions.contains_key("escapeExileCards"));
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = ChooseTargets::new(&chosen);
        let result = engine.apply_priority_action(escape, &mut provider);
        let [request] = provider.requests.as_slice() else {
            panic!("one escape card selection");
        };
        let Some(DecisionChoice::CardSelection {
            minimum, maximum, ..
        }) = &request.choice
        else {
            panic!("escape asks for a card selection");
        };
        assert_eq!((*minimum, *maximum), (1, fuel.len()));
        assert!(!request.options.is_empty());
        if legal {
            result.expect("three card types pay the escape");
            assert_eq!(
                engine.state.players[0]
                    .exile
                    .iter()
                    .map(|card| card.instance_id.as_str())
                    .collect::<BTreeSet<_>>(),
                chosen.iter().copied().collect::<BTreeSet<_>>()
            );
        } else {
            // The decision states its condition, and refuses with it.
            let error = result.expect_err("two card types do not pay");
            assert!(
                error
                    .to_string()
                    .contains("at least 3 different values of cardType"),
                "{error}"
            );
            assert!(engine.state.players[0].exile.is_empty());
            assert_eq!(engine.state.players[0].mana_pool.len(), 1);
        }
    }
}
