//! Graveyard-exile payments chosen while paying (CR 601.2g-h): a cast
//! declares HOW MANY graveyard cards delve (CR 702.66a-b) or an exact escape
//! exile (CR 702.138a) uses; the player chooses WHICH cards when the cost is
//! paid, through the decision provider, and the engine records exactly those
//! cards for the rules that read them (Murktide Regent's entry counters).
use super::*;
use std::time::Instant;

const MURKTIDE_ORACLE: &str = "Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFlying\nThis creature enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.\nWhenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on this creature.";

/// Chooses fixed cards for a card selection and the first option otherwise;
/// records every card-selection request it answers.
struct ChooseCards {
    selected: Vec<String>,
    requests: Vec<EngineDecisionRequest>,
}

impl ChooseCards {
    fn new(selected: &[&str]) -> Self {
        Self {
            selected: selected.iter().map(|id| id.to_string()).collect(),
            requests: Vec::new(),
        }
    }
}

impl DecisionProvider for ChooseCards {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }

    fn choose_card_instance_ids(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        self.requests.push(request.clone());
        Ok(self.selected.clone())
    }
}

fn murktide_regent() -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Murktide Regent".to_string(),
        type_line: "Creature - Dragon".to_string(),
        mana_cost: Some("{5}{U}{U}".to_string()),
        oracle_text: Some(MURKTIDE_ORACLE.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{MURKTIDE_ORACLE}");
    let mut definition = test_definition("murktide-regent", "Creature - Dragon");
    definition.name = "Murktide Regent".to_string();
    definition.mana_cost = "{5}{U}{U}".to_string();
    definition.power = Some("3".to_string());
    definition.toughness = Some("3".to_string());
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance("murktide-regent", definition, "player-0")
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

/// A main-phase engine with Murktide in hand, `{U}{U}` plus `generic`
/// colorless mana floating and the given graveyard cards.
fn murktide_engine(graveyard: &[(&str, &str)], generic: usize) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = vec![murktide_regent()];
    engine.state.players[0].graveyard = graveyard
        .iter()
        .map(|(id, type_line)| test_instance(id, test_definition(id, type_line), "player-0"))
        .collect();
    let mut pool = vec!["U", "U"];
    pool.extend(std::iter::repeat_n("C", generic));
    engine.state.players[0].mana_pool = mana_pool(&pool);
    engine
}

fn murktide_casts(engine: &GameEngine) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("murktide-regent")
        })
        .collect()
}

fn delve_count(action: &LegalAction) -> u64 {
    action
        .decisions
        .get("delveCardsCount")
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

/// Legal-action enumeration declares one cast per delve count (0..=5 for
/// Murktide's `{5}`), never one per graveyard subset, so the option count is
/// independent of the graveyard size. Timings are printed for the report.
#[test]
fn delve_legal_actions_scale_with_the_count_not_the_graveyard_subsets() {
    const TYPES: [&str; 5] = ["Instant", "Sorcery", "Creature", "Land", "Artifact"];
    let mut measurements = Vec::new();
    for size in [10_usize, 20, 40] {
        let ids = (0..size)
            .map(|index| format!("fuel-{index}"))
            .collect::<Vec<_>>();
        let graveyard = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.as_str(), TYPES[index % TYPES.len()]))
            .collect::<Vec<_>>();
        for mana in ["pool", "lands"] {
            let mut engine = murktide_engine(&graveyard, 5);
            if mana == "lands" {
                // The mana comes from seven untapped Islands instead.
                engine.state.players[0].mana_pool.clear();
                for index in 0..7 {
                    let id = format!("island-{index}");
                    let mut land =
                        test_instance(&id, test_definition(&id, "Basic Land - Island"), "player-0");
                    land.controller = "player-0".to_string();
                    engine.state.players[0].battlefield.push(land);
                }
            }
            let started = Instant::now();
            let casts = murktide_casts(&engine);
            let elapsed = started.elapsed();
            eprintln!(
                "[delve-bench] graveyard={size} mana={mana} murktideCastActions={} elapsedMs={:.1}",
                casts.len(),
                elapsed.as_secs_f64() * 1000.0
            );
            measurements.push((size, casts));
        }
    }
    for (size, casts) in measurements {
        let counts = casts.iter().map(delve_count).collect::<BTreeSet<_>>();
        assert_eq!(
            counts,
            (0..=5).collect::<BTreeSet<_>>(),
            "graveyard {size}: one cast per delve count"
        );
        assert_eq!(casts.len(), 6, "graveyard {size}: no subset enumeration");
        assert!(
            casts
                .iter()
                .all(|cast| !cast.decisions.contains_key("delveCards")),
            "graveyard {size}: the exact cards are chosen while paying"
        );
    }
}

/// Murktide's entry counters count the instant and sorcery cards the player
/// actually chose to exile, for two different choices of the same count.
#[test]
fn murktide_counters_follow_the_cards_chosen_while_paying_delve() {
    let graveyard = [
        ("instant-a", "Instant"),
        ("instant-b", "Instant"),
        ("sorcery-a", "Sorcery"),
        ("creature-a", "Creature"),
        ("creature-b", "Creature"),
        ("creature-c", "Creature"),
        ("land-a", "Land"),
    ];
    for (chosen, expected_counters) in [
        (
            [
                "instant-a",
                "creature-a",
                "instant-b",
                "creature-b",
                "sorcery-a",
            ],
            3,
        ),
        (
            [
                "creature-a",
                "creature-b",
                "land-a",
                "instant-b",
                "creature-c",
            ],
            1,
        ),
    ] {
        let mut engine = murktide_engine(&graveyard, 0);
        let cast = murktide_casts(&engine)
            .into_iter()
            .find(|action| delve_count(action) == 5)
            .expect("{U}{U} with five exiled cards casts Murktide");
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = ChooseCards::new(&chosen);
        engine
            .apply_priority_action(&cast, &mut provider)
            .expect("delve pays with the chosen cards");

        let [request] = provider.requests.as_slice() else {
            panic!("exactly one delve card selection: {:?}", provider.requests);
        };
        assert_eq!(request.kind, DecisionKind::ResolutionChoice);
        assert_eq!(request.player_id, "player-0");
        let Some(DecisionChoice::CardSelection {
            decision_id,
            candidate_card_instance_ids,
            minimum,
            maximum,
            ..
        }) = &request.choice
        else {
            panic!("delve asks for a card selection: {request:?}");
        };
        assert_eq!(decision_id, "delveCards");
        assert_eq!((*minimum, *maximum), (5, 5));
        assert_eq!(
            candidate_card_instance_ids
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            graveyard.iter().map(|(id, _)| *id).collect::<BTreeSet<_>>(),
            "every other graveyard card can pay delve"
        );
        assert!(
            !request.options.is_empty(),
            "previews serve index providers"
        );

        let exiled = engine.state.players[0]
            .exile
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(exiled, chosen.iter().copied().collect::<BTreeSet<_>>());
        let delve_event = engine
            .state
            .events
            .iter()
            .rev()
            .find(|event| event.kind == "cardsExiledForDelve")
            .expect("the delve exile is recorded");
        assert_eq!(delve_event.detail["cardIds"], json!(chosen));
        let stack_decisions = &engine
            .state
            .stack
            .last()
            .expect("Murktide is cast")
            .decisions;
        assert_eq!(stack_decisions["delveCards"], json!(chosen));

        engine
            .resolve_top_stack(&mut provider)
            .expect("Murktide resolves");
        let regent = engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == "murktide-regent")
            .expect("Murktide is on the battlefield");
        assert_eq!(
            regent.counters.get("+1/+1").copied().unwrap_or(0),
            expected_counters,
            "chosen {chosen:?}"
        );
    }
}

/// A selection of the wrong size or naming a card outside the graveyard is
/// rejected before any cost is paid.
#[test]
fn delve_rejects_a_choice_that_does_not_match_the_declared_count() {
    let graveyard = [
        ("instant-a", "Instant"),
        ("instant-b", "Instant"),
        ("creature-a", "Creature"),
    ];
    for chosen in [vec!["instant-a"], vec!["instant-a", "not-in-the-graveyard"]] {
        let mut engine = murktide_engine(&graveyard, 3);
        let cast = murktide_casts(&engine)
            .into_iter()
            .find(|action| delve_count(action) == 2)
            .expect("a two-card delve cast is legal");
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let error = engine
            .apply_priority_action(&cast, &mut ChooseCards::new(&chosen))
            .expect_err("the selection must pay the declared count");
        assert!(
            error.to_string().contains("delveCards"),
            "unexpected error: {error}"
        );
        assert_eq!(engine.state.players[0].graveyard.len(), 3);
        assert!(engine.state.players[0].exile.is_empty());
        assert!(
            engine.state.players[0]
                .hand
                .iter()
                .any(|card| card.instance_id == "murktide-regent")
        );
    }
}

/// When the graveyard holds exactly the declared count there is nothing to
/// choose; no decision is requested.
#[test]
fn delve_with_a_forced_selection_requests_no_decision() {
    let graveyard = [("instant-a", "Instant"), ("sorcery-a", "Sorcery")];
    let mut engine = murktide_engine(&graveyard, 3);
    let cast = murktide_casts(&engine)
        .into_iter()
        .find(|action| delve_count(action) == 2)
        .expect("a two-card delve cast is legal");
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut provider = ChooseCards::new(&[]);
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("delve exiles the only two cards");
    assert!(provider.requests.is_empty());
    assert_eq!(engine.state.players[0].exile.len(), 2);
}

/// `Escape—{R}, Exile three other cards from your graveyard.`: one escape
/// declaration with its exile count; the player chooses the cards.
#[test]
fn escape_exile_cards_are_chosen_while_paying() {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand.clear();
    engine.state.players[0].mana_pool = mana_pool(&["R"]);
    let mut escaping = test_definition("escaping-card", "Creature");
    escaping.mana_cost = "{4}{R}".to_string();
    escaping.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "escape",
            "costs": [
                { "kind": "payMana", "manaCost": "{R}" },
                {
                    "kind": "exileGraveyardCards",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "where": { "kind": "not", "operand": { "kind": "cardTypeContains", "value": "Land" } },
                    "excludeSource": true,
                    "quantity": { "kind": "exactly", "count": { "kind": "integer", "value": 3 } },
                    "decisionId": "escapeExileCards",
                },
            ],
        },
    }));
    engine.state.players[0].graveyard = vec![test_instance("escaping-card", escaping, "player-0")];
    let fuel = (0..30)
        .map(|index| format!("fuel-{index}"))
        .collect::<Vec<_>>();
    for id in &fuel {
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, "Instant"),
            "player-0",
        ));
    }
    engine.state.players[0].graveyard.push(test_instance(
        "land-fuel",
        test_definition("land-fuel", "Land"),
        "player-0",
    ));
    let escapes = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.card_instance_id.as_deref() == Some("escaping-card")
                && action.decisions.get("useEscape").and_then(Value::as_bool) == Some(true)
        })
        .collect::<Vec<_>>();
    let [escape] = escapes.as_slice() else {
        panic!(
            "one escape declaration, not one per subset: {}",
            escapes.len()
        );
    };
    assert_eq!(escape.decisions["escapeExileCardsCount"], json!(3));
    assert!(!escape.decisions.contains_key("escapeExileCards"));

    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let chosen = ["fuel-7", "fuel-29", "fuel-3"];
    let mut provider = ChooseCards::new(&chosen);
    engine
        .apply_priority_action(escape, &mut provider)
        .expect("escape casts the card and exiles the chosen cards");
    let [request] = provider.requests.as_slice() else {
        panic!("one escape card selection");
    };
    let Some(DecisionChoice::CardSelection {
        decision_id,
        candidate_card_instance_ids,
        minimum,
        maximum,
        ..
    }) = &request.choice
    else {
        panic!("escape asks for a card selection");
    };
    assert_eq!(decision_id, "escapeExileCards");
    assert_eq!((*minimum, *maximum), (3, 3));
    assert_eq!(
        candidate_card_instance_ids, &fuel,
        "the predicate excludes the land"
    );
    assert_eq!(
        engine.state.players[0]
            .exile
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>(),
        chosen.iter().copied().collect::<BTreeSet<_>>()
    );
    assert_eq!(
        engine
            .state
            .stack
            .last()
            .map(|object| object.card.instance_id.as_str()),
        Some("escaping-card")
    );
}
