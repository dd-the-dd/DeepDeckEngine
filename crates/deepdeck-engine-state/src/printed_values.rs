//! The power, toughness, loyalty and defense every card prints, held by the
//! engine so a game never depends on what its caller sends or omits.
//!
//! The table is keyed by English face name (`data/printed-values`, built by
//! `scripts/build-printed-values.py`). For a card it knows, the table wins over
//! the caller. A card it does not know (a custom card, or one newer than the
//! table) keeps the caller's values, and a few cards of one name that print
//! different values keep them too, the table being unable to tell which it is.
//! Tokens and copies take their values from the effect that makes them.

use crate::{CardDefinition, printed_counter_value};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/printed-values/printed-values-v1.tsv"
));

/// What one face prints.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrintedValue {
    PowerToughness(&'static str, &'static str),
    Loyalty(&'static str),
    Defense(&'static str),
}

/// Keyed in lowercase: a saved deck may hold a name as it was typed.
fn table() -> &'static HashMap<String, Vec<PrintedValue>> {
    static VALUES: OnceLock<HashMap<String, Vec<PrintedValue>>> = OnceLock::new();
    VALUES.get_or_init(|| {
        let mut values = HashMap::<_, Vec<_>>::new();
        for (name, value) in TABLE.lines().filter_map(|line| line.split_once('\t')) {
            let value = if let Some((power, toughness)) = value.split_once('/') {
                PrintedValue::PowerToughness(power, toughness)
            } else if let Some(loyalty) = value.strip_prefix('L') {
                PrintedValue::Loyalty(loyalty)
            } else if let Some(defense) = value.strip_prefix('D') {
                PrintedValue::Defense(defense)
            } else {
                continue;
            };
            values.entry(name.to_lowercase()).or_default().push(value);
        }
        values
    })
}

/// What the face of this name prints, unless the table does not know it or
/// knows several cards of that name.
pub fn printed_value(face_name: &str) -> Option<PrintedValue> {
    match table().get(&face_name.trim().to_lowercase())?.as_slice() {
        [value] => Some(*value),
        _ => None,
    }
}

fn is_type(type_line: &str, card_type: &str) -> bool {
    type_line
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case(card_type))
}

fn first_face(text: &str) -> &str {
    text.split(" // ").next().unwrap_or_default()
}

/// Gives the card the values its faces print, whatever the caller stated.
pub fn restore_printed_values(card: &mut CardDefinition) {
    if card.is_token || card.is_game_piece || is_type(&card.type_line, "Token") {
        return;
    }
    let mut has_faces = false;
    for rule in &mut card.rules {
        for layout in ["transformFaces", "splitFaces"] {
            let Some(faces) = rule.get_mut(layout).and_then(Value::as_array_mut) else {
                continue;
            };
            has_faces = true;
            for face in faces {
                match face["name"].as_str().and_then(printed_value) {
                    Some(PrintedValue::PowerToughness(power, toughness)) => {
                        face["power"] = power.into();
                        face["toughness"] = toughness.into();
                    }
                    Some(PrintedValue::Loyalty(loyalty)) => face["loyalty"] = loyalty.into(),
                    Some(PrintedValue::Defense(defense)) => face["defense"] = defense.into(),
                    None => {}
                }
            }
        }
    }
    let type_line = first_face(&card.type_line);
    let (field, text, value) = match printed_value(first_face(&card.name)) {
        Some(PrintedValue::PowerToughness(power, toughness)) => {
            card.power = Some(power.to_string());
            card.toughness = Some(toughness.to_string());
            return;
        }
        Some(PrintedValue::Loyalty(loyalty)) if is_type(type_line, "Planeswalker") => {
            ("startingLoyalty", "Starting loyalty", loyalty)
        }
        Some(PrintedValue::Defense(defense)) if is_type(type_line, "Battle") => {
            ("startingDefense", "Starting defense", defense)
        }
        _ => return,
    };
    let Some(value) = printed_counter_value(value) else {
        return;
    };
    let mut stated = has_faces;
    for rule in &mut card.rules {
        if rule.get(field).is_some() {
            rule[field] = value.clone();
            stated = true;
        }
    }
    if !stated {
        card.rules
            .push(json!({ "kind": "rulesMarker", "text": text, field: value }));
    }
}
