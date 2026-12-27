use super::super::*;

/// The `enchant` keyword ability of a card definition, if it has one.
pub(in crate::engine) fn enchant_ability_of(definition: &CardDefinition) -> Option<&Value> {
    definition.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("keywordAbility")
            && value_kind(&rule["ability"]) == Some("enchant"))
        .then_some(&rule["ability"])
    })
}

pub(in crate::engine) fn escalate_cost(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| {
            escalate_ability_supported(&rule["ability"]).then(|| &rule["ability"]["cost"])
        })
}

pub(in crate::engine) fn escalate_payment_count(decisions: &BTreeMap<String, Value>) -> usize {
    decisions
        .get("chosenModes")
        .and_then(Value::as_array)
        .map(|modes| modes.len().saturating_sub(1))
        .unwrap_or(0)
}

pub(in crate::engine) fn companion_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| companion_ability_supported(&rule["ability"]).then(|| &rule["ability"]))
}

pub(in crate::engine) fn companion_deck_condition_met(
    ability: &Value,
    main_deck_size: usize,
    game_mode: GameMode,
    cards: &[CardDefinition],
) -> bool {
    let minimum_deck_size = match game_mode {
        GameMode::Legacy | GameMode::Free => crate::game_rules::LEGACY_MINIMUM_DECK_SIZE,
        GameMode::Commander | GameMode::DuelCommander => crate::game_rules::COMMANDER_DECK_SIZE,
        GameMode::Training => crate::game_rules::TRAINING_DECK_SIZE,
        GameMode::Training2 => crate::game_rules::TRAINING2_DECK_SIZE,
    };
    match value_kind(&ability["deckCondition"]) {
        Some("minimumDeckSizeExtra") => integer_value(&ability["deckCondition"]["count"])
            .and_then(|extra| usize::try_from(extra).ok())
            .is_some_and(|extra| main_deck_size >= minimum_deck_size.saturating_add(extra)),
        Some("noRepeatedManaSymbol") => cards
            .iter()
            .filter(|card| is_deck_library_card_for_mode(card, game_mode))
            .all(|card| {
                let mut seen = BTreeSet::new();
                parse_mana_symbols(&card.mana_cost)
                    .into_iter()
                    .all(|symbol| seen.insert(symbol))
            }),
        // CR 702.139a: every starting-deck card matching `where` has a name
        // no other such card has (Lutri, the Spellchaser).
        Some("distinctCardNames") => {
            let condition = &ability["deckCondition"];
            let mut seen = BTreeSet::new();
            cards
                .iter()
                .filter(|card| is_deck_library_card_for_mode(card, game_mode))
                .filter(|card| {
                    condition["where"].is_null() || matches_card_filter(*card, &condition["where"])
                })
                .all(|card| seen.insert(card.name.as_str()))
        }
        Some("everyStartingDeckCard") => {
            let condition = &ability["deckCondition"];
            cards
                .iter()
                .filter(|card| is_deck_library_card_for_mode(card, game_mode))
                .filter(|card| {
                    condition["where"].is_null() || matches_card_filter(*card, &condition["where"])
                })
                .all(|card| matches_card_filter(card, &condition["satisfies"]))
        }
        _ => false,
    }
}

pub(in crate::engine) fn splice_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| splice_ability_supported(&rule["ability"]).then(|| &rule["ability"]))
}

pub(in crate::engine) fn replace_rule_decision_ids(
    value: &mut Value,
    replacements: &BTreeMap<String, String>,
) {
    match value {
        Value::String(current) => {
            if let Some(replacement) = replacements.get(current) {
                *current = replacement.clone();
            }
        }
        Value::Array(values) => {
            for value in values {
                replace_rule_decision_ids(value, replacements);
            }
        }
        Value::Object(values) => {
            for value in values.values_mut() {
                replace_rule_decision_ids(value, replacements);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

pub(in crate::engine) fn scoped_splice_spell_rules(card: &CardInstance) -> Vec<Value> {
    let mut rules = card
        .definition
        .printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("spellAbility"))
        .cloned()
        .collect::<Vec<_>>();
    let replacements = rules
        .iter()
        .flat_map(|rule| {
            rule["declaration"]["decisions"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .filter_map(|decision| decision["id"].as_str())
        .map(|id| (id.to_string(), format!("splice:{}:{id}", card.instance_id)))
        .collect::<BTreeMap<_, _>>();
    for rule in &mut rules {
        replace_rule_decision_ids(rule, &replacements);
    }
    rules
}

pub(in crate::engine) fn kicker_costs(value: &Value) -> Vec<&Value> {
    if let Some(costs) = value["costs"].as_array() {
        costs.iter().collect()
    } else if value.get("cost").is_some() {
        vec![&value["cost"]]
    } else {
        Vec::new()
    }
}

pub(in crate::engine) fn kicker_cost_decision_id(cost: &Value) -> Option<String> {
    let cost_key = match value_kind(cost) {
        Some("payMana") => cost["manaCost"].as_str()?.to_string(),
        _ => serde_json::to_string(cost).ok()?,
    };
    Some(format!("kickerPaid:{cost_key}"))
}

pub(in crate::engine) fn prototype_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .map(|rule| &rule["ability"])
        .find(|ability| prototype_ability_supported(ability))
}

pub(in crate::engine) fn morph_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .map(|rule| &rule["ability"])
        .find(|ability| morph_ability_supported(ability))
}

pub(in crate::engine) fn face_down_creature_definition(card: &CardDefinition) -> CardDefinition {
    CardDefinition {
        id: format!("face-down:{}", card.id),
        name: "Face-down creature".to_string(),
        type_line: "Creature".to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        rules: keyword_programs::face_down_rules(card),
    }
}

pub(in crate::engine) fn miracle_cost(card: &CardDefinition) -> Option<&str> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| {
            miracle_ability_supported(&rule["ability"])
                .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                .flatten()
        })
}

pub(in crate::engine) fn waterbend_decision_id(rule_index: usize) -> String {
    format!("waterbendPaid:{rule_index}")
}

pub(in crate::engine) fn offspring_decision_id(rule_index: usize) -> String {
    format!("offspringPaid:{rule_index}")
}

pub(in crate::engine) fn teamwork_decision_id(rule_index: usize) -> String {
    format!("teamworkCreatures:{rule_index}")
}

pub(in crate::engine) fn replicate_decision_id(instance_index: usize) -> String {
    format!("replicateCount:{instance_index}")
}

pub(in crate::engine) fn dash_cost(card: &CardDefinition) -> Option<&str> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| {
            dash_ability_supported(&rule["ability"])
                .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                .flatten()
        })
}

pub(in crate::engine) fn blitz_cost(card: &CardDefinition) -> Option<&str> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| {
            blitz_ability_supported(&rule["ability"])
                .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                .flatten()
        })
}

pub(in crate::engine) fn flashback_cost(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| {
            flashback_ability_supported(&rule["ability"]).then(|| &rule["ability"]["cost"])
        })
}

/// Whether the card's graveyard-cast cost is reduced by a tapped creature's
/// power (harmonize, CR 702.180a).
pub(in crate::engine) fn flashback_taps_creature_for_reduction(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility")
            && flashback_ability_supported(&rule["ability"])
            && rule["ability"]["reduction"].as_str() == Some(HARMONIZE_REDUCTION)
    })
}

pub(in crate::engine) fn flashback_mana_cost(card: &CardDefinition) -> Option<&str> {
    flashback_cost(card).and_then(|cost| {
        cost["manaCost"].as_str().or_else(|| {
            cost["costs"]
                .as_array()?
                .iter()
                .find(|part| value_kind(part) == Some("payMana"))?["manaCost"]
                .as_str()
        })
    })
}

pub(in crate::engine) fn mayhem_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| mayhem_ability_supported(&rule["ability"]).then(|| &rule["ability"]))
}

pub(in crate::engine) fn mayhem_mana_cost(card: &CardDefinition) -> Option<&str> {
    mayhem_ability(card).and_then(|ability| ability["cost"]["manaCost"].as_str())
}

pub(in crate::engine) fn graveyard_discard_cast_ability(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility")
            && value_kind(&rule["ability"]) == Some("graveyardCastWithDiscard")
    })
}

pub(in crate::engine) fn escape_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| escape_ability_supported(&rule["ability"]).then(|| &rule["ability"]))
}

pub(in crate::engine) fn escape_mana_cost(card: &CardDefinition) -> Option<&str> {
    escape_ability(card).and_then(|ability| ability["costs"][0]["manaCost"].as_str())
}

pub(in crate::engine) fn impending_ability(card: &CardDefinition) -> Option<&Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("keywordAbility"))
        .find_map(|rule| impending_ability_supported(&rule["ability"]).then(|| &rule["ability"]))
}

pub(in crate::engine) fn impending_mana_cost(card: &CardDefinition) -> Option<&str> {
    impending_ability(card).and_then(|ability| ability["cost"]["manaCost"].as_str())
}
