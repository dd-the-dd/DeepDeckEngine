//! Lowering of a type chosen while an effect resolves (CR 608.2d): a card
//! type (CR 205.2a), a land type (CR 205.3i), or a creature type other than
//! named ones (CR 205.3m).
//!
//! The object grammar reads `of the chosen type` / `of that type` as one
//! symbolic reference to the program's chosen type
//! (`chosenCreatureType` over `RESOLUTION_CREATURE_TYPE_DECISION`). The
//! reference does not know the class of the type; the producing choice
//! does. Once the program is lowered, a card-type or land-type choice
//! rebinds every such reference to its own class and decision id, so the
//! engine reads `cardTypeContains` / `subtypeContains` of the chosen value.
//! A reference left on the creature-type id is refused here; a choice that
//! nothing reads is refused by the rule-level `contextual_binding` check, as
//! the reader may follow an optional sentence that holds the choice.
use super::super::*;
use crate::oracle::contextual_binding::{
    RESOLUTION_CARD_TYPE_DECISION, RESOLUTION_CREATURE_TYPE_DECISION,
    RESOLUTION_LAND_TYPE_DECISION, RESOLUTION_SECOND_CARD_TYPE_DECISION,
    RESOLUTION_SECOND_LAND_TYPE_DECISION,
};

/// Prefix of the symbolic decision an ordinal chosen-type reference reads
/// (`the second chosen type`) until the program binds it to the choice of
/// that rank. A placeholder left unbound refuses the program.
const ORDINAL_CHOSEN_TYPE_PREFIX: &str = "programChosenType#";

/// The symbolic decision of the `ordinal`-th (1-based) type the program
/// chose. The first is also the program's unranked chosen type.
pub(in crate::oracle::canonical) fn ordinal_chosen_type_placeholder(ordinal: u8) -> String {
    format!("{ORDINAL_CHOSEN_TYPE_PREFIX}{ordinal}")
}

/// The rebinding a card-type or land-type choice applies to the program's
/// chosen-type references: the reader kind and the decision it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ChosenTypeReader {
    kind: &'static str,
    decision: &'static str,
    /// The subtype class a `becomes that type` change sets, when the chosen
    /// type is a subtype (CR 205.3).
    subtype_class: Option<&'static str>,
}

/// Whether `value` reads the program's chosen type: the shared object
/// reference (`of the chosen type`) or a subtype change (`becomes that
/// type`). Each must follow its producing choice in program order.
pub(in crate::oracle::canonical) fn reads_program_chosen_type(value: &Value) -> bool {
    names_decision(value, RESOLUTION_CREATURE_TYPE_DECISION) && !produces_creature_type(value)
}

/// Whether `value` holds the creature-type choice itself (a nested body
/// that chooses and then reads binds its own references).
fn produces_creature_type(value: &Value) -> bool {
    (value["kind"].as_str() == Some("chooseCreatureType")
        && value["id"].as_str() == Some(RESOLUTION_CREATURE_TYPE_DECISION))
        || match value {
            Value::Object(values) => values.values().any(produces_creature_type),
            Value::Array(values) => values.iter().any(produces_creature_type),
            _ => false,
        }
}

/// The choice step of one type domain, and the reader rebinding its later
/// references need (none for a creature type: the shared creature-type
/// reference already reads it).
pub(in crate::oracle::canonical) fn lower_type_choice(
    node: &TypeChoiceNode,
) -> (Value, Option<ChosenTypeReader>) {
    match node.class {
        ChosenTypeClass::Creature => {
            let mut choice = json!({
                "kind": "chooseCreatureType",
                "id": RESOLUTION_CREATURE_TYPE_DECISION,
                "player": controller(),
            });
            if !node.options.is_empty() {
                choice["options"] = json!(node.options);
            }
            if !node.excluded.is_empty() {
                choice["excludedOptions"] = json!(node.excluded);
            }
            (choice, None)
        }
        ChosenTypeClass::Card => (
            json!({
                "kind": "chooseOption",
                "id": RESOLUTION_CARD_TYPE_DECISION,
                "player": controller(),
                "options": node.options,
            }),
            Some(ChosenTypeReader {
                kind: "chosenCardType",
                decision: RESOLUTION_CARD_TYPE_DECISION,
                subtype_class: None,
            }),
        ),
        ChosenTypeClass::Land => (
            if node.is_basic_land_type() {
                json!({
                    "kind": "chooseBasicLandType",
                    "id": RESOLUTION_LAND_TYPE_DECISION,
                    "player": controller(),
                })
            } else {
                json!({
                    "kind": "chooseOption",
                    "id": RESOLUTION_LAND_TYPE_DECISION,
                    "player": controller(),
                    "options": node.options,
                })
            },
            Some(ChosenTypeReader {
                kind: "chosenLandType",
                decision: RESOLUTION_LAND_TYPE_DECISION,
                subtype_class: Some("land"),
            }),
        ),
    }
}

/// Rebinds every chosen-type reference of `value` to `reader`.
fn rebind(value: &mut Value, reader: ChosenTypeReader) {
    if value["kind"].as_str() == Some("chosenCreatureType")
        && value["decisionId"].as_str() == Some(RESOLUTION_CREATURE_TYPE_DECISION)
    {
        *value = json!({"kind": reader.kind, "decisionId": reader.decision});
        return;
    }
    if value["kind"].as_str() == Some("modifySubtypeSet")
        && value["subtypes"]["decisionId"].as_str() == Some(RESOLUTION_CREATURE_TYPE_DECISION)
        && let Some(class) = reader.subtype_class
    {
        value["subtypeClass"] = json!(class);
        value["subtypes"] = decision_result(reader.decision);
        return;
    }
    match value {
        Value::Object(values) => values.values_mut().for_each(|value| rebind(value, reader)),
        Value::Array(values) => values.iter_mut().for_each(|value| rebind(value, reader)),
        _ => {}
    }
}

/// Whether any string of `value` names `decision`.
fn names_decision(value: &Value, decision: &str) -> bool {
    match value {
        Value::String(text) => text == decision,
        Value::Object(values) => values.values().any(|value| names_decision(value, decision)),
        Value::Array(values) => values.iter().any(|value| names_decision(value, decision)),
        _ => false,
    }
}

/// The type choice a lowered nested sentence holds (`you may choose a card
/// type. If you do, ...`): whether it chose a type, and the reader
/// rebinding its references in the enclosing program need.
pub(in crate::oracle::canonical) fn nested_type_choice(
    effects: &[Value],
) -> Option<Option<ChosenTypeReader>> {
    if effects.iter().any(produces_creature_type) {
        return Some(None);
    }
    [
        (RESOLUTION_CARD_TYPE_DECISION, "chosenCardType", None),
        (
            RESOLUTION_LAND_TYPE_DECISION,
            "chosenLandType",
            Some("land"),
        ),
    ]
    .into_iter()
    .find(|(decision, _, _)| effects.iter().any(|effect| produces(effect, decision)))
    .map(|(decision, kind, subtype_class)| {
        Some(ChosenTypeReader {
            kind,
            decision,
            subtype_class,
        })
    })
}

/// Whether `value` holds a choice step producing `decision`.
fn produces(value: &Value, decision: &str) -> bool {
    (matches!(
        value["kind"].as_str(),
        Some("chooseOption" | "chooseBasicLandType")
    ) && value["id"].as_str() == Some(decision))
        || match value {
            Value::Object(values) => values.values().any(|value| produces(value, decision)),
            Value::Array(values) => values.iter().any(|value| produces(value, decision)),
            _ => false,
        }
}

/// Rebinds the program's chosen-type references to the card-type or
/// land-type choice. A reference of another shape that still names the
/// creature-type decision (a mana restriction, a `becomes that type` of a
/// card type) has no reader of this class and fails.
pub(in crate::oracle::canonical) fn bind_chosen_type_readers(
    effects: &mut [Value],
    reader: ChosenTypeReader,
) -> Result<(), &'static str> {
    effects.iter_mut().for_each(|effect| rebind(effect, reader));
    if effects
        .iter()
        .any(|effect| names_decision(effect, RESOLUTION_CREATURE_TYPE_DECISION))
    {
        return Err("a reader of the chosen card or land type the object grammar composes");
    }
    Ok(())
}

/// The choice steps of coordinated type choices (`choose a land type and a
/// basic land type`, CR 608.2d), in Oracle order, and the reader of each.
/// The first keeps its class's decision id, the second takes the second id
/// of its class. Only card-type and land-type choices are coordinated, and
/// at most two: a later ordinal names one of them.
pub(in crate::oracle::canonical) fn lower_type_choice_list(
    nodes: &[TypeChoiceNode],
) -> Result<(Vec<Value>, Vec<ChosenTypeReader>), &'static str> {
    if nodes.len() > 2 {
        return Err("at most two coordinated type choices");
    }
    let mut choices = Vec::new();
    let mut readers = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let (mut choice, reader) = lower_type_choice(node);
        let Some(mut reader) = reader else {
            return Err("a card-type or land-type choice in a coordinated type choice");
        };
        if index == 1 {
            let second = if node.class == ChosenTypeClass::Card {
                RESOLUTION_SECOND_CARD_TYPE_DECISION
            } else {
                RESOLUTION_SECOND_LAND_TYPE_DECISION
            };
            choice["id"] = json!(second);
            reader.decision = second;
        }
        choices.push(choice);
        readers.push(reader);
    }
    Ok((choices, readers))
}

/// Rebinds the ordinal chosen-type references (`becomes the second chosen
/// type`) to the coordinated choice of that rank. A reference without a
/// choice of its rank, or a subtype change of a choice that is no subtype
/// (a card type), is refused.
pub(in crate::oracle::canonical) fn bind_ordinal_chosen_type_readers(
    effects: &mut [Value],
    readers: &[ChosenTypeReader],
) -> Result<(), &'static str> {
    fn rebind_ordinal(value: &mut Value, readers: &[ChosenTypeReader]) -> Result<(), &'static str> {
        let rank = |value: &Value| {
            value
                .as_str()
                .and_then(|id| id.strip_prefix(ORDINAL_CHOSEN_TYPE_PREFIX))
                .and_then(|ordinal| ordinal.parse::<usize>().ok())
                .filter(|ordinal| *ordinal >= 1)
                .map(|ordinal| ordinal - 1)
        };
        if value["kind"].as_str() == Some("modifySubtypeSet")
            && let Some(index) = rank(&value["subtypes"]["decisionId"])
        {
            let reader = readers
                .get(index)
                .ok_or("an earlier coordinated type choice of each ordinal chosen type")?;
            let class = reader
                .subtype_class
                .ok_or("a chosen subtype for a type change that sets the chosen type")?;
            value["subtypeClass"] = json!(class);
            value["subtypes"] = decision_result(reader.decision);
            return Ok(());
        }
        if value["kind"].as_str() == Some("chosenCreatureType")
            && let Some(index) = rank(&value["decisionId"])
        {
            let reader = readers
                .get(index)
                .ok_or("an earlier coordinated type choice of each ordinal chosen type")?;
            *value = json!({"kind": reader.kind, "decisionId": reader.decision});
            return Ok(());
        }
        match value {
            Value::Object(values) => values
                .values_mut()
                .try_for_each(|value| rebind_ordinal(value, readers)),
            Value::Array(values) => values
                .iter_mut()
                .try_for_each(|value| rebind_ordinal(value, readers)),
            _ => Ok(()),
        }
    }
    effects
        .iter_mut()
        .try_for_each(|effect| rebind_ordinal(effect, readers))?;
    if effects.iter().any(names_ordinal_placeholder) {
        return Err("an earlier coordinated type choice of each ordinal chosen type");
    }
    Ok(())
}

/// Whether any string of `value` is an unbound ordinal chosen-type reference.
fn names_ordinal_placeholder(value: &Value) -> bool {
    match value {
        Value::String(text) => text.starts_with(ORDINAL_CHOSEN_TYPE_PREFIX),
        Value::Object(values) => values.values().any(names_ordinal_placeholder),
        Value::Array(values) => values.iter().any(names_ordinal_placeholder),
        _ => false,
    }
}
