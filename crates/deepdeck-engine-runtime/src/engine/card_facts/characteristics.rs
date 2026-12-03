use super::super::*;

pub(in crate::engine) fn parse_stat(value: &Option<String>) -> i32 {
    value
        .as_deref()
        .and_then(|raw| raw.parse::<i32>().ok())
        .unwrap_or(0)
}

pub(in crate::engine) fn current_power(card: &CardInstance) -> i32 {
    parse_stat(&card.definition.power) + card.counters.get("+1/+1").copied().unwrap_or(0)
        - card.counters.get("-1/-1").copied().unwrap_or(0)
        + card.power_modifier
}

pub(in crate::engine) fn cards_can_match_distinct_colors(
    card_colors: &[BTreeSet<String>],
    available: &BTreeSet<String>,
) -> bool {
    fn assign(
        card_colors: &[BTreeSet<String>],
        available: &BTreeSet<String>,
        used: &mut BTreeSet<String>,
        index: usize,
    ) -> bool {
        if index == card_colors.len() {
            return true;
        }
        let candidates = card_colors[index]
            .iter()
            .filter(|color| available.contains(*color) && !used.contains(*color))
            .cloned()
            .collect::<Vec<_>>();
        for color in candidates {
            used.insert(color.clone());
            let matched = assign(card_colors, available, used, index + 1);
            used.remove(&color);
            if matched {
                return true;
            }
        }
        false
    }

    let mut ordered = card_colors.to_vec();
    ordered.sort_by_key(BTreeSet::len);
    assign(&ordered, available, &mut BTreeSet::new(), 0)
}

pub(in crate::engine) fn current_toughness(card: &CardInstance) -> i32 {
    parse_stat(&card.definition.toughness) + card.counters.get("+1/+1").copied().unwrap_or(0)
        - card.counters.get("-1/-1").copied().unwrap_or(0)
        + card.toughness_modifier
}

pub(in crate::engine) fn reset_after_leaving_battlefield(card: &mut CardInstance) {
    if let Some(printed_definition) = &card.printed_definition {
        card.definition = printed_definition.clone();
    }
    card.tapped = false;
    card.summoning_sick = false;
    card.damage_marked = 0;
    card.power_modifier = 0;
    card.toughness_modifier = 0;
    card.counters.clear();
    card.flags.clear();
    card.battle_protector = None;
    card.attached_to = None;
    apply_card_face(card, 0);
}

pub(in crate::engine) fn card_color_symbols(card: &CardDefinition) -> BTreeSet<String> {
    let mut symbols = parse_mana_symbols(&card.mana_cost)
        .into_iter()
        .flat_map(|symbol| {
            symbol
                .split('/')
                .filter(|part| ["W", "U", "B", "R", "G"].contains(part))
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    for symbol in card
        .printed_rules()
        .iter()
        .flat_map(|rule| rule["colorIndicator"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
    {
        symbols.insert(symbol.to_string());
    }
    for symbol in card
        .printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("rulesMarker"))
        .flat_map(|rule| rule["colorIdentity"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|symbol| ["W", "U", "B", "R", "G"].contains(symbol))
    {
        symbols.insert(symbol.to_string());
    }
    symbols
}

pub(in crate::engine) fn card_matches_protection_quality(
    card: &CardDefinition,
    quality: &str,
) -> bool {
    let quality = quality
        .trim()
        .trim_start_matches("from ")
        .trim_end_matches('s');
    if quality.eq_ignore_ascii_case("everything") {
        return true;
    }
    if quality.eq_ignore_ascii_case("spells that are one or more color")
        || quality.eq_ignore_ascii_case("spells that are one or more colors")
    {
        return !card_color_symbols(card).is_empty();
    }
    if let Some(symbol) = color_name_to_symbol(quality) {
        return card_color_symbols(card).contains(symbol);
    }
    has_card_type(card, quality) || type_line_contains(&card.type_line, quality)
}

pub(in crate::engine) fn mana_value(card: &CardDefinition) -> i32 {
    parse_mana_symbols(
        keyword_programs::front_face_mana_cost(card).unwrap_or(card.mana_cost.as_str()),
    )
    .into_iter()
    .map(|symbol| {
        symbol
            .parse::<i32>()
            .unwrap_or_else(|_| i32::from(symbol != "X"))
    })
    .sum()
}

pub(in crate::engine) fn distinct_card_types<'a>(
    cards: impl IntoIterator<Item = &'a CardDefinition>,
) -> BTreeSet<&'static str> {
    const CARD_TYPES: [&str; 9] = [
        "Artifact",
        "Battle",
        "Creature",
        "Enchantment",
        "Instant",
        "Kindred",
        "Land",
        "Planeswalker",
        "Sorcery",
    ];
    cards
        .into_iter()
        .flat_map(|card| {
            CARD_TYPES
                .into_iter()
                .filter(move |card_type| has_card_type(card, card_type))
        })
        .collect()
}

pub(in crate::engine) fn mana_value_with_decisions(
    card: &CardDefinition,
    decisions: &BTreeMap<String, Value>,
) -> i32 {
    let variable_symbols = parse_mana_symbols(&card.mana_cost)
        .into_iter()
        .filter(|symbol| symbol == "X")
        .count() as i32;
    let variable_value = decisions
        .get("xValue")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(0)
        .max(0);
    mana_value(card) + variable_symbols * variable_value
}
