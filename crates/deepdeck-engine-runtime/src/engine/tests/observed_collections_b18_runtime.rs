//! Real Oracle text -> primitive IR -> engine behavior for the observed card
//! collections of batch 18: a population's milled or revealed cards are one
//! collection (CR 101.4, 608.2c), a restated producer stays readable across
//! an intervening action, a whole-zone reveal is read `from it`, a quantified
//! unless frame performs any member action, and a delayed action captures a
//! result an earlier optional step produced.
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
    assert_eq!(parsed.status, "canonical", "{oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// The one rule whose IR mentions `marker`.
fn rule_with(rules: &[Value], marker: &str) -> Value {
    rules
        .iter()
        .find(|rule| rule.to_string().contains(marker))
        .cloned()
        .unwrap_or_else(|| panic!("a rule mentioning {marker} in {rules:#?}"))
}

fn card(id: &str, type_line: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), owner)
}

fn stack_for(rule: &Value, type_line: &str) -> StackObject {
    StackObject {
        id: "stack:observed-collections".to_string(),
        controller: "player-0".to_string(),
        card: card("observed-collections-source", type_line, "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// Accepts (or declines) every permission and payment, takes the first
/// option of every other request, and records every option offered.
struct Provider {
    accept: bool,
    offered: Vec<String>,
}

impl Provider {
    fn accepting() -> Self {
        Self {
            accept: true,
            offered: Vec::new(),
        }
    }
    fn declining() -> Self {
        Self {
            accept: false,
            offered: Vec::new(),
        }
    }
}

impl DecisionProvider for Provider {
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
            .position(|action| declines(action) != self.accept)
            .unwrap_or(0))
    }
}

fn resolve(engine: &mut GameEngine, rule: &Value, stack: &StackObject, provider: &mut Provider) {
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        provider,
    )
    .expect("the ability resolves");
}

fn ids(cards: &[CardInstance]) -> Vec<String> {
    cards.iter().map(|card| card.instance_id.clone()).collect()
}

#[test]
fn gyruda_chooses_among_the_cards_every_player_milled() {
    let rules = parsed_rules(
        "Gyruda, Doom of Depths",
        "Legendary Creature — Demon Kraken",
        "When Gyruda enters, each player mills four cards. Put a creature card with an even mana value from among the milled cards onto the battlefield under your control.",
    );
    let rule = rule_with(&rules, "milledCards");
    let mut engine = test_engine(2);
    // Only the opponent mills creature cards: the controller's own milled
    // cards are noncreature, so the chosen card proves the union.
    engine.state.players[0].library = (0..5)
        .map(|index| card(&format!("own-{index}"), "Instant", "player-0"))
        .collect();
    engine.state.players[1].library = vec![
        card("opponent-bottom", "Creature — Bear", "player-1"),
        card("opponent-milled-creature", "Creature — Horror", "player-1"),
        card("opponent-milled-a", "Sorcery", "player-1"),
        card("opponent-milled-b", "Land", "player-1"),
        card("opponent-milled-c", "Instant", "player-1"),
    ];
    // A creature card already in a graveyard is never a candidate.
    engine.state.players[1].graveyard.push(card(
        "old-graveyard-creature",
        "Creature — Bear",
        "player-1",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = stack_for(&rule, "Legendary Creature — Demon Kraken");
    let mut provider = Provider::accepting();
    resolve(&mut engine, &rule, &stack, &mut provider);
    assert!(
        ids(&engine.state.players[0].battlefield).contains(&"opponent-milled-creature".to_string()),
        "the opponent's milled creature enters under the controller's control: {:?}",
        ids(&engine.state.players[0].battlefield)
    );
    assert!(
        provider
            .offered
            .iter()
            .all(|option| !option.contains("old-graveyard-creature")),
        "a card the mill did not put there is never offered: {:?}",
        provider.offered
    );
    assert_eq!(engine.state.players[0].library.len(), 1);
    assert_eq!(ids(&engine.state.players[1].library), ["opponent-bottom"]);
}

#[test]
fn an_if_you_do_branch_restates_the_milled_cards_after_other_actions() {
    // Unused combination: a mill, an intervening draw, an optional discard
    // producer, and `from among the milled cards` in its outcome body.
    let rules = parsed_rules(
        "Probe Sifter",
        "Sorcery",
        "Mill three cards, then draw a card. You may discard a card. If you do, put a creature card from among the milled cards into your hand.",
    );
    let rule = rule_with(&rules, "milledCards");
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    engine.state.players[0].graveyard.push(card(
        "old-graveyard-creature",
        "Creature — Bear",
        "player-0",
    ));
    // The library's top is its last card.
    engine.state.players[0].library = vec![
        card("library-bottom", "Instant", "player-0"),
        card("drawn-card", "Sorcery", "player-0"),
        card("milled-creature", "Creature — Zombie", "player-0"),
        card("milled-a", "Instant", "player-0"),
        card("milled-b", "Land", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = stack_for(&rule, "Sorcery");
    let mut provider = Provider::accepting();
    resolve(&mut engine, &rule, &stack, &mut provider);
    assert!(
        ids(&engine.state.players[0].hand).contains(&"milled-creature".to_string()),
        "the milled creature card is returned: {:?}",
        ids(&engine.state.players[0].hand)
    );
    assert!(
        provider
            .offered
            .iter()
            .filter(|option| option.contains("Creature"))
            .all(|option| !option.contains("old-graveyard-creature")),
        "only the milled cards are candidates: {:?}",
        provider.offered
    );
}

#[test]
fn manabond_puts_the_lands_of_the_revealed_hand_onto_the_battlefield() {
    let rules = parsed_rules(
        "Manabond",
        "Enchantment",
        "At the beginning of your end step, you may reveal your hand and put all land cards from it onto the battlefield. If you do, discard your hand.",
    );
    let rule = rule_with(&rules, "revealCards");
    let mut engine = test_engine(2);
    engine.state.players[0].hand = vec![
        card("hand-forest", "Basic Land — Forest", "player-0"),
        card("hand-island", "Basic Land — Island", "player-0"),
        card("hand-spell", "Instant", "player-0"),
    ];
    engine.state.players[0].graveyard.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = stack_for(&rule, "Enchantment");
    let mut provider = Provider::accepting();
    resolve(&mut engine, &rule, &stack, &mut provider);
    let battlefield = ids(&engine.state.players[0].battlefield);
    assert!(
        battlefield.contains(&"hand-forest".to_string())
            && battlefield.contains(&"hand-island".to_string()),
        "every revealed land enters: {battlefield:?}"
    );
    assert!(engine.state.players[0].hand.is_empty());
    assert_eq!(ids(&engine.state.players[0].graveyard), ["hand-spell"]);
}

#[test]
fn rishadan_brigand_makes_each_opponent_who_does_not_pay_sacrifice() {
    let rules = parsed_rules(
        "Rishadan Brigand",
        "Creature — Human Pirate",
        "When this creature enters, each opponent sacrifices a permanent of their choice unless they pay {3}.",
    );
    let rule = rule_with(&rules, "tryPayCost");
    let mut engine = test_engine(2);
    // The opponent controls no mana source and cannot pay.
    engine.state.players[1].battlefield.clear();
    engine.state.players[1]
        .battlefield
        .push(card("opponent-relic", "Artifact", "player-1"));
    engine.state.players[0]
        .battlefield
        .push(card("own-relic", "Artifact", "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let stack = stack_for(&rule, "Creature — Human Pirate");
    let mut provider = Provider::accepting();
    resolve(&mut engine, &rule, &stack, &mut provider);
    assert!(engine.state.players[1].battlefield.is_empty());
    assert!(
        ids(&engine.state.players[1].graveyard).contains(&"opponent-relic".to_string()),
        "the opponent sacrificed its permanent"
    );
    assert!(ids(&engine.state.players[0].battlefield).contains(&"own-relic".to_string()));
}

#[test]
fn purphoros_captures_the_card_an_earlier_optional_step_put_onto_the_battlefield() {
    let oracle = "{2}{R}: You may put a red creature card or an artifact creature card from your hand onto the battlefield. Sacrifice it at the beginning of the next end step.";
    let rules = parsed_rules(
        "Purphoros, Bronze-Blooded",
        "Legendary Enchantment Creature — God",
        oracle,
    );
    let rule = rule_with(&rules, "installDelayedStepTrigger");
    for accept in [true, false] {
        let mut engine = test_engine(2);
        engine.state.players[0].hand = vec![card(
            "hand-construct",
            "Artifact Creature — Construct",
            "player-0",
        )];
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let stack = stack_for(&rule, "Legendary Enchantment Creature — God");
        let mut provider = if accept {
            Provider::accepting()
        } else {
            Provider::declining()
        };
        // Declining the optional step leaves the capture without a
        // producer: the delayed sacrifice names no object.
        resolve(&mut engine, &rule, &stack, &mut provider);
        assert_eq!(
            ids(&engine.state.players[0].battlefield).contains(&"hand-construct".to_string()),
            accept,
            "the card enters only when the step is performed"
        );
    }
}
