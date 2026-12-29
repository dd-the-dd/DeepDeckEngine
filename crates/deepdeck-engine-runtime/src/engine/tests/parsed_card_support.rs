//! Shared helpers of the runtime proofs that start from real Oracle text:
//! the parsed rules of one card, a stack object over a card, a permanent
//! that carries parsed rules and a provider that picks by wanted value.
use super::*;

pub(super) fn parsed_rules(
    name: &str,
    type_line: &str,
    mana_cost: &str,
    oracle: &str,
) -> Vec<Value> {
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
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        // The card's rules hold a keyword's expanded rules, as composed.
        .flat_map(|rule| {
            if value_kind(&rule) == Some("keywordExpansion") {
                rule["rules"].as_array().cloned().unwrap_or_default()
            } else {
                vec![rule]
            }
        })
        .collect::<Vec<_>>();
    for rule in &rules {
        assert!(rule_is_executable(rule), "{rule:#}");
    }
    rules
}

/// Picks, for each request, the first option whose decisions name the next
/// wanted value; without a wanted value it takes the first option.
#[derive(Default)]
pub(super) struct Wanted {
    pub(super) values: Vec<&'static str>,
    pub(super) requests: usize,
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

/// Answers every request with the option at the wanted index and keeps who
/// was asked.
pub(super) struct Asked {
    pub(super) answers: Vec<usize>,
    pub(super) players: Vec<String>,
}

impl DecisionProvider for Asked {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.players.push(request.player_id.clone());
        Ok(self.answers.remove(0))
    }
}

pub(super) fn stack_for(card: CardInstance, ability_kind: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: card.controller.clone(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// Puts a permanent with these rules under `player`'s control.
pub(super) fn put_permanent(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    type_line: &str,
    rules: Vec<Value>,
) {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let owner = format!("player-{player}");
    let mut card = test_instance(id, definition, &owner);
    card.controller = owner;
    engine.state.players[player].battlefield.push(card);
}

pub(super) fn permanent<'a>(engine: &'a GameEngine, id: &str) -> Option<&'a CardInstance> {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
}

/// Runs the effects of a parsed rule as an object `card` put on the stack.
pub(super) fn run_effects(
    engine: &mut GameEngine,
    rule: &Value,
    card: CardInstance,
    provider: &mut dyn DecisionProvider,
) {
    let kind = value_kind(rule).expect("a rule kind").to_string();
    let stack_object = stack_for(card, &kind);
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            provider,
        )
        .expect("the parsed effects run");
}
