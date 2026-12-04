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
    // A resolved color-setting effect recorded on this object (CR 105.3),
    // including one on a spell on the stack, replaces its printed colors.
    if let Some(colors) = effect_domains::marker_colors(card) {
        return colors.into_iter().collect();
    }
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
    // CR 105.3: `in addition to its other colors` joins these colors.
    symbols.extend(effect_domains::marker_added_colors(card));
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

/// `each of its colors` (CR 702.16a, 105.2): the quality source shares a
/// color with the protected object itself.
pub(in crate::engine) const PROTECTED_OBJECT_COLORS: &str = "sharesColorWithProtected";

/// The symbolic chosen values a quality may read before its choice is made:
/// a value stored as the permanent enters is bound into its rules
/// (`stored_choice_binding.rs`), a value chosen while a grant resolves is
/// materialized before the grant runs (`materialize_resolution_choices`).
const CHOSEN_QUALITY_READERS: [&str; 3] = ["chosenColor", "chosenCreatureType", "chosenCardType"];

/// A quality predicate made only of characteristics a source carries, each
/// of which the definition view evaluates (CR 702.16a).
fn source_characteristic_supported(predicate: &Value) -> bool {
    match value_kind(predicate) {
        Some("and" | "or") => predicate["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(source_characteristic_supported)
        }),
        Some("not") => source_characteristic_supported(&predicate["operand"]),
        Some(kind) if CHOSEN_QUALITY_READERS.contains(&kind) => predicate["decisionId"].is_string(),
        Some(_) => object_predicate::definition_atom_supported(predicate),
        None => false,
    }
}

/// CR 702.16a, 702.11d: one quality of a protection or `hexproof from`:
/// an established quality name, the protected object's colors, or a
/// characteristic predicate of the source read by the shared object filter.
pub(in crate::engine) fn protection_quality_supported(quality: &Value) -> bool {
    match quality {
        Value::String(quality) => !quality.trim().is_empty(),
        _ if value_kind(quality) == Some(PROTECTED_OBJECT_COLORS) => true,
        _ => source_characteristic_supported(quality),
    }
}

/// A nonempty list of supported qualities.
pub(in crate::engine) fn protection_qualities_supported(qualities: &Value) -> bool {
    qualities.as_array().is_some_and(|qualities| {
        !qualities.is_empty() && qualities.iter().all(protection_quality_supported)
    })
}

/// The one matcher of a protection quality against the source of damage,
/// of a block, of a target or of an attachment (CR 702.16b-e). A quality
/// name keeps its established reading; a predicate is the shared object
/// filter of the source; `each of its colors` reads the protected object's
/// colors, computed only when that quality is present. A chosen value not
/// yet bound protects from nothing: no quality has been chosen.
pub(in crate::engine) fn card_matches_protection_quality_value(
    source: &CardDefinition,
    quality: &Value,
    protected_colors: impl FnOnce() -> BTreeSet<String>,
) -> bool {
    match quality {
        Value::String(quality) => card_matches_protection_quality(source, quality),
        _ if value_kind(quality) == Some(PROTECTED_OBJECT_COLORS) => {
            let source_colors = card_color_symbols(source);
            !source_colors.is_empty() && !protected_colors().is_disjoint(&source_colors)
        }
        _ => source_characteristic_supported(quality) && matches_card_filter(source, quality),
    }
}

/// Whether any quality of a `from` list covers `source`.
pub(in crate::engine) fn card_matches_any_protection_quality(
    source: &CardDefinition,
    qualities: &Value,
    protected_colors: impl Fn() -> BTreeSet<String>,
) -> bool {
    qualities.as_array().is_some_and(|qualities| {
        qualities.iter().any(|quality| {
            card_matches_protection_quality_value(source, quality, &protected_colors)
        })
    })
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
