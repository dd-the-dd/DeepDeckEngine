use super::super::*;

pub(in crate::engine) fn type_line_contains(type_line: &str, value: &str) -> bool {
    // A subtype written with punctuation (`Urza's`, `Power-Plant`, CR
    // 205.3i) is one whitespace-separated word of the type line; either
    // apostrophe spells it.
    if value.contains(|character: char| !character.is_alphanumeric()) {
        let normalize = |word: &str| word.replace('\u{2019}', "'").to_lowercase();
        let value = normalize(value);
        return type_line
            .split_whitespace()
            .any(|word| normalize(word) == value);
    }
    type_line
        .split(|character: char| !character.is_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(value))
}

pub(in crate::engine) fn has_card_type(card: &CardDefinition, card_type: &str) -> bool {
    type_line_contains(&card.type_line, card_type)
}

/// Whether the type line names a card type (CR 205.2a). Every rule about how a
/// card is played or where it may go reads its types.
pub(in crate::engine) fn has_a_card_type(card: &CardDefinition) -> bool {
    [
        "artifact",
        "battle",
        "conspiracy",
        "creature",
        "dungeon",
        "enchantment",
        "instant",
        "kindred",
        "land",
        "phenomenon",
        "plane",
        "planeswalker",
        "scheme",
        "sorcery",
        "tribal",
        "vanguard",
    ]
    .into_iter()
    .any(|card_type| has_card_type(card, card_type))
}

/// The printed characteristic this card's type requires and its definition does
/// not state: power and toughness (CR 208.1, 301.7a), loyalty (CR 306.5a) or
/// defense (CR 310.4a). Without it the rules would read a silent zero. Every
/// face the card can enter as is checked; `*` and `X` are printed values.
pub(in crate::engine) fn missing_printed_characteristic(
    card: &CardDefinition,
) -> Option<&'static str> {
    let stated = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    let missing = |type_line: &str, power: bool, toughness: bool, loyalty: bool, defense: bool| {
        let has = |card_type: &str| type_line_contains(type_line, card_type);
        if (has("Creature") || has("Vehicle")) && !(power && toughness) {
            Some("power and toughness")
        } else if has("Planeswalker") && !loyalty {
            Some("loyalty")
        } else if has("Battle") && !defense {
            Some("defense")
        } else {
            None
        }
    };
    let faces = card
        .printed_rules()
        .iter()
        .flat_map(|rule| [&rule["transformFaces"], &rule["splitFaces"]])
        .filter_map(Value::as_array)
        .flatten()
        .collect::<Vec<_>>();
    if !faces.is_empty() {
        let counters = |value: &Value| value.as_str().and_then(printed_counter_value).is_some();
        let is_walker = |face: &Value| {
            type_line_contains(
                face["typeLine"].as_str().unwrap_or_default(),
                "Planeswalker",
            )
        };
        // A planeswalker that transforms where it is (Garruk Relentless) keeps
        // its counters: its other face prints no loyalty.
        let front_loyalty = is_walker(faces[0]) && counters(&faces[0]["loyalty"]);
        return faces.into_iter().find_map(|face| {
            missing(
                face["typeLine"].as_str().unwrap_or_default(),
                stated(face["power"].as_str()),
                stated(face["toughness"].as_str()),
                front_loyalty || counters(&face["loyalty"]),
                counters(&face["defense"]),
            )
        });
    }
    let marked = |field: &str| {
        card.printed_rules()
            .iter()
            .any(|rule| !rule[field].is_null())
    };
    missing(
        card.type_line.split("//").next().unwrap_or_default(),
        stated(card.power.as_deref()),
        stated(card.toughness.as_deref()),
        marked("startingLoyalty"),
        marked("startingDefense"),
    )
}

pub(in crate::engine) fn split_type_line(type_line: &str) -> Option<(&str, &str)> {
    [" \u{2014} ", " - ", " \u{2013} "]
        .into_iter()
        .find_map(|separator| type_line.split_once(separator))
}

pub(in crate::engine) fn type_line_subtypes(type_line: &str) -> &str {
    split_type_line(type_line)
        .map(|(_, subtypes)| subtypes)
        .unwrap_or_default()
}

pub(in crate::engine) fn has_card_subtype(card: &CardDefinition, subtype: &str) -> bool {
    type_line_contains(type_line_subtypes(&card.type_line), subtype)
}

pub(in crate::engine) fn is_land(card: &CardDefinition) -> bool {
    has_card_type(card, "land")
}

pub(in crate::engine) fn is_creature(card: &CardDefinition) -> bool {
    has_card_type(card, "creature")
}

pub(in crate::engine) fn is_instant(card: &CardDefinition) -> bool {
    has_card_type(card, "instant")
}

pub(in crate::engine) fn is_sorcery(card: &CardDefinition) -> bool {
    has_card_type(card, "sorcery")
}

pub(in crate::engine) fn is_deck_library_card(card: &CardDefinition) -> bool {
    !card.is_sideboard
        && !card.is_token
        && !card.is_game_piece
        && !has_card_type(card, "token")
        && !is_commander_definition(card)
        && !super::super::command_zone::is_variant_deck_card(card)
}

pub(in crate::engine) fn is_deck_library_card_for_mode(
    card: &CardDefinition,
    game_mode: GameMode,
) -> bool {
    if game_mode == GameMode::Training {
        !card.is_sideboard
            && !card.is_token
            && !card.is_game_piece
            && !has_card_type(card, "token")
            && !super::super::command_zone::is_variant_deck_card(card)
    } else {
        is_deck_library_card(card)
    }
}

pub(in crate::engine) fn is_sideboard_card(card: &CardDefinition) -> bool {
    card.is_sideboard && !card.is_token && !card.is_game_piece && !has_card_type(card, "token")
}

pub(in crate::engine) fn is_permanent(card: &CardDefinition) -> bool {
    !is_instant(card) && !is_sorcery(card) && !is_land(card)
}

pub(in crate::engine) fn is_commander_definition(card: &CardDefinition) -> bool {
    card.is_commander
        || card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker") && rule["text"].as_str() == Some("Commander")
        })
}

pub(in crate::engine) fn is_deck_commander_card(card: &CardDefinition) -> bool {
    !card.is_sideboard
        && !card.is_token
        && !card.is_game_piece
        && !has_card_type(card, "token")
        && is_commander_definition(card)
}

pub(in crate::engine) fn is_room_definition(card: &CardDefinition) -> bool {
    card.type_line
        .split("//")
        .any(|face| type_line_contains(face, "Room"))
        && card.mana_cost.contains("//")
}

pub(in crate::engine) fn room_mana_costs(card: &CardDefinition) -> Vec<String> {
    card.mana_cost
        .split("//")
        .map(str::trim)
        .filter(|cost| !cost.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}
