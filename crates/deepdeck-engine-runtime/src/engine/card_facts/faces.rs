use super::super::*;

pub(in crate::engine) fn card_instance(
    player_id: &str,
    definition: &CardDefinition,
    index: usize,
) -> CardInstance {
    let mut card = CardInstance {
        instance_id: format!("{player_id}:{}:{index}", definition.id),
        definition: definition.clone().into(),
        printed_definition: Some(definition.clone().into()),
        owner: player_id.to_string(),
        controller: player_id.to_string(),
        tapped: false,
        summoning_sick: false,
        damage_marked: 0,
        power_modifier: 0,
        toughness_modifier: 0,
        counters: BTreeMap::new(),
        flags: BTreeMap::new(),
        battle_protector: None,
        attached_to: None,
    };
    apply_card_face(&mut card, 0);
    // The card starts outside the battlefield (CR 604.3).
    crate::engine::off_battlefield_characteristics::apply_off_battlefield_characteristics(
        &mut card,
    );
    card
}

pub(in crate::engine) fn apply_card_face(card: &mut CardInstance, face_index: usize) -> bool {
    let printed = card
        .printed_definition
        .as_ref()
        .unwrap_or(&card.definition)
        .clone();
    let Some(face) = printed.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("rulesMarker"))
            .then(|| rule["transformFaces"].as_array())
            .flatten()
            .and_then(|faces| faces.get(face_index))
    }) else {
        return false;
    };

    let mut definition = printed.clone();
    definition.name = face["name"].as_str().unwrap_or(&printed.name).to_string();
    definition.type_line = face["typeLine"]
        .as_str()
        .unwrap_or(&printed.type_line)
        .to_string();
    definition.mana_cost = face["manaCost"].as_str().unwrap_or_default().to_string();
    definition.power = face
        .get("power")
        .filter(|value| !value.is_null())
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    definition.toughness = face
        .get("toughness")
        .filter(|value| !value.is_null())
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    definition.printed_rules_mut().retain(|rule| {
        rule["activeFaceIndex"]
            .as_u64()
            .is_none_or(|index| index == face_index as u64)
    });
    let starting_loyalty = face["loyalty"]
        .as_str()
        .and_then(|loyalty| loyalty.parse::<i32>().ok());
    for rule in definition.printed_rules_mut() {
        if value_kind(rule) != Some("rulesMarker") || !rule["transformFaces"].is_array() {
            continue;
        }
        if let Some(starting_loyalty) = starting_loyalty {
            rule["startingLoyalty"] = Value::from(starting_loyalty);
        } else if let Some(rule) = rule.as_object_mut() {
            rule.remove("startingLoyalty");
        }
    }
    definition.printed_rules_mut().extend(
        card.definition
            .printed_rules()
            .iter()
            .filter(|rule| rule.get("activeFaceIndex").is_none())
            .filter(|rule| !printed.printed_rules().contains(rule))
            .cloned(),
    );
    if let Some(mut counters) = face_entering_counters(face) {
        counters["activeFaceIndex"] = Value::from(face_index as u64);
        definition.printed_rules_mut().push(counters);
    }
    card.definition = definition;
    if face_index == 0 {
        card.flags.remove("transformed");
    } else {
        card.flags.insert("transformed".to_string(), true);
    }
    true
}

/// The loyalty (CR 306.5b) or defense (CR 310.4b) a face states, as the marker
/// its permanent reads when it enters.
fn face_entering_counters(face: &Value) -> Option<Value> {
    let printed = |field: &str| face[field].as_str().and_then(printed_counter_value);
    let mut marker = json!({ "kind": "rulesMarker" });
    if let Some(loyalty) = printed("loyalty") {
        marker["startingLoyalty"] = loyalty;
    }
    if let Some(defense) = printed("defense") {
        marker["startingDefense"] = defense;
    }
    marker
        .as_object()
        .is_some_and(|marker| marker.len() > 1)
        .then_some(marker)
}

pub(in crate::engine) fn split_face_definitions(card: &CardDefinition) -> Vec<CardDefinition> {
    let Some(faces) = card.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("rulesMarker"))
            .then(|| rule["splitFaces"].as_array())
            .flatten()
    }) else {
        return Vec::new();
    };
    faces
        .iter()
        .filter_map(|face| {
            let mut definition = card.clone();
            definition.name = face["name"].as_str()?.to_string();
            definition.type_line = face["typeLine"].as_str()?.to_string();
            definition.mana_cost = face["manaCost"].as_str().unwrap_or_default().to_string();
            definition.power = face["power"].as_str().map(ToOwned::to_owned);
            definition.toughness = face["toughness"].as_str().map(ToOwned::to_owned);
            let mut rules = face["rules"].as_array()?.clone();
            rules.extend(face_entering_counters(face));
            definition.set_printed_rules(rules);
            Some(definition)
        })
        .collect()
}

pub(in crate::engine) fn replace_exact_json_string(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::Array(values) => {
            for value in values {
                replace_exact_json_string(value, from, to);
            }
        }
        Value::Object(values) => {
            for value in values.values_mut() {
                replace_exact_json_string(value, from, to);
            }
        }
        Value::String(text) if text == from => *text = to.to_string(),
        _ => {}
    }
}

pub(in crate::engine) fn namespace_rule_declarations(rule: &mut Value, namespace: &str) {
    let decision_ids = rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|decision| decision["id"].as_str().map(ToOwned::to_owned))
        .collect::<Vec<_>>();
    for decision_id in decision_ids {
        replace_exact_json_string(rule, &decision_id, &format!("{namespace}:{decision_id}"));
    }
}

pub(in crate::engine) fn fused_split_definition(card: &CardDefinition) -> Option<CardDefinition> {
    let faces = split_face_definitions(card);
    if faces.len() < 2
        || !faces.iter().all(|face| {
            face.printed_rules().iter().any(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("fuse")
            })
        })
    {
        return None;
    }
    let mut definition = card.clone();
    definition.mana_cost = faces
        .iter()
        .map(|face| face.mana_cost.as_str())
        .collect::<String>();
    definition.set_printed_rules(
        faces
            .into_iter()
            .enumerate()
            .flat_map(|(face_index, face)| {
                face.into_printed_rules()
                    .into_iter()
                    .map(move |mut rule| {
                        namespace_rule_declarations(&mut rule, &format!("fuse{face_index}"));
                        rule
                    })
                    .collect::<Vec<_>>()
            })
            .collect(),
    );
    Some(definition)
}

pub(in crate::engine) fn apply_split_face(card: &mut CardInstance, face_index: usize) -> bool {
    let printed = card
        .printed_definition
        .as_ref()
        .unwrap_or(&card.definition)
        .clone();
    let Some(definition) = split_face_definitions(&printed).into_iter().nth(face_index) else {
        return false;
    };
    card.definition = definition.into();
    true
}
