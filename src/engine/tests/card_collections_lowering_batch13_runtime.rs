//! Real Oracle text -> primitive IR -> engine behavior for the observed card
//! collections of batch 13: a later sentence of the same program reads the
//! cards an earlier sentence observed (CR 608.2c), through an optional
//! resolution cost, and chooses only among exactly those cards.
use super::*;

fn parsed_rules(type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Collection Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{B}".to_string()),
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
    assert_eq!(parsed.status, "canonical", "{oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn card(id: &str, type_line: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), owner)
}

/// Accepts every permission and payment, takes the first option of every
/// other request, and records every option it was offered.
#[derive(Default)]
struct AcceptAndRecord {
    offered: Vec<String>,
}

impl DecisionProvider for AcceptAndRecord {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.options.is_empty() {
            return Err(EngineError::new(format!("{} offers no option", request.id)));
        }
        for action in &request.options {
            self.offered
                .push(serde_json::to_string(&action.decisions).unwrap_or_default());
        }
        // A resolution payment offers its decline as its own action kind.
        let declines = |action: &LegalAction| {
            action.kind == ActionKind::DeclinePayment
                || action
                    .decisions
                    .values()
                    .any(|value| *value == json!(["Decline"]) || *value == json!(false))
        };
        Ok(request
            .options
            .iter()
            .position(|action| !declines(action))
            .unwrap_or(0))
    }
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-4"))]
#[test]
fn optional_cost_outcome_chooses_only_among_the_cards_an_earlier_sentence_milled() {
    // The mill and the outcome are separate sentences of one program: the
    // outcome body reads the milled cards (Ripples of Undeath's shape).
    let rules = parsed_rules(
        "Sorcery",
        "Mill three cards. Then you may pay 1 life. If you do, put a card from among those cards into your hand.",
    );
    let rule = rules
        .iter()
        .find(|rule| rule["kind"].as_str() == Some("spellAbility"))
        .cloned()
        .unwrap_or_else(|| panic!("a spell ability in {rules:#?}"));
    let mut engine = test_engine(2);
    // The opening hand is emptied so the hand holds only what the spell
    // puts there.
    engine.state.players[0].hand.clear();
    // A creature card already in the graveyard is never a candidate.
    engine.state.players[0].graveyard.push(card(
        "old-graveyard-card",
        "Creature — Bear",
        "player-0",
    ));
    // The library's top is its last card: the three top cards are milled.
    engine.state.players[0].library = vec![
        card("library-bottom", "Creature — Elf", "player-0"),
        card("milled-a", "Creature — Zombie", "player-0"),
        card("milled-b", "Instant", "player-0"),
        card("milled-c", "Land", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = card("collection-probe", "Sorcery", "player-0");
    let stack = StackObject {
        id: "stack:collection-probe".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut provider = AcceptAndRecord::default();
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut provider,
    )
    .expect("the spell resolves");
    let hand = engine.state.players[0]
        .hand
        .iter()
        .map(|card| card.instance_id.clone())
        .collect::<Vec<_>>();
    assert_eq!(hand.len(), 1, "one card is put into the hand: {hand:?}");
    assert!(
        ["milled-a", "milled-b", "milled-c"].contains(&hand[0].as_str()),
        "the chosen card is one of the milled cards: {hand:?}"
    );
    assert!(
        provider
            .offered
            .iter()
            .all(|option| !option.contains("old-graveyard-card")),
        "a graveyard card the mill did not put there is never offered: {:?}",
        provider.offered
    );
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "library-bottom"),
        "only the top three cards were milled"
    );
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-4"))]
#[test]
fn an_observation_made_on_one_path_is_no_antecedent_after_its_block() {
    // The look happens only when the cost is paid: a later sentence after
    // the block has no antecedent for `those cards` and the program is
    // refused, never read as an empty collection. (A sentence acting only on
    // the observed cards right after the outcome sentence continues that
    // outcome, `card_action.rs`; here an unrelated sentence ends it first.)
    let request = OracleCardParseRequest {
        card_name: "Escape Probe".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some(
            "Draw a card. You may pay {1}. If you do, look at the top two cards of your library. You gain 1 life. Put one of those cards into your hand."
                .to_string(),
        ),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_ne!(parsed.status, "canonical");
}
