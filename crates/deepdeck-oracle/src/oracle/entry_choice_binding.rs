//! Card-level binding of choices stored as a permanent enters (CR 614.12).
//!
//! `the chosen color` / `the chosen type` read by an ability that is not an
//! effect program has no resolution-time producer. On a permanent, its
//! producer is the `As ... enters, choose ...` replacement of the same face,
//! which stores the value on the permanent (`storeDecision`). Each ability is
//! parsed alone, so the reference stays symbolic with the resolution decision
//! id; this pass, run after card composition and before binding validation,
//! binds it to the stored decision when
//!
//! - the reading rule produces no value of that choice itself, and
//! - the same face has exactly one entry replacement storing a choice of a
//!   kind the reference reads.
//!
//! Otherwise the reference keeps its resolution id and the contextual
//! validator rejects it explicitly. The engine materializes the stored value
//! into the permanent's rules when the choice is made.
use serde_json::{Value, json};

use crate::oracle::contextual_binding::{
    ENTRY_NUMBER_REFERENCE, ENTRY_PLAYER_REFERENCE, RESOLUTION_CARD_NAME_DECISION,
    RESOLUTION_COLOR_DECISION, RESOLUTION_CREATURE_TYPE_DECISION,
};
use crate::oracle::model::{ParsedOracleAbility, ParserDiagnostic};

/// One symbolic reference kind and the entry choices that can produce it.
struct ChoiceReference {
    reference_kind: &'static str,
    resolution_id: &'static str,
    producer_kinds: &'static [&'static str],
}

/// `of the chosen color` reads a color; `N mana of the chosen color`
/// produces it; `of the chosen type` reads the subtype chosen as the
/// permanent entered, a creature type or a basic land type (CR 205.3), or
/// the card type it chose (CR 205.2), then read as a card type.
const CHOICE_REFERENCES: [ChoiceReference; 8] = [
    // `the chosen player`, `the chosen player's hand`.
    ChoiceReference {
        reference_kind: "storedPlayer",
        resolution_id: ENTRY_PLAYER_REFERENCE,
        producer_kinds: &["chooseEntryPlayer"],
    },
    // `protection from the chosen player` (CR 702.16k).
    ChoiceReference {
        reference_kind: "controlledByChosenPlayer",
        resolution_id: ENTRY_PLAYER_REFERENCE,
        producer_kinds: &["chooseEntryPlayer"],
    },
    // `equal to the chosen number`.
    ChoiceReference {
        reference_kind: "chosenNumber",
        resolution_id: ENTRY_NUMBER_REFERENCE,
        producer_kinds: &["chooseEntryNumber"],
    },
    ChoiceReference {
        reference_kind: "chosenColor",
        resolution_id: RESOLUTION_COLOR_DECISION,
        producer_kinds: &["chooseColor"],
    },
    // `is the chosen color`: the static color-setting modifier reads the
    // color its source stored as it entered (CR 105.3).
    ChoiceReference {
        reference_kind: "setStoredColor",
        resolution_id: RESOLUTION_COLOR_DECISION,
        producer_kinds: &["chooseColor"],
    },
    ChoiceReference {
        reference_kind: "storedColor",
        resolution_id: RESOLUTION_COLOR_DECISION,
        producer_kinds: &["chooseColor"],
    },
    ChoiceReference {
        reference_kind: "chosenCreatureType",
        resolution_id: RESOLUTION_CREATURE_TYPE_DECISION,
        producer_kinds: &[
            "chooseCreatureType",
            "chooseBasicLandType",
            "chooseCardType",
        ],
    },
    // `with the chosen name` reads the card name stored as it entered.
    ChoiceReference {
        reference_kind: "chosenCardName",
        resolution_id: RESOLUTION_CARD_NAME_DECISION,
        producer_kinds: &["chooseCardName"],
    },
];

/// A choice stored by an entry replacement: its face, kind and decision id.
struct StoredEntryChoice {
    face_id: Option<String>,
    kind: String,
    decision_id: String,
    /// The index of the enter trigger that chooses it, which stores the
    /// choice on its source once a reader is bound to it.
    trigger: Option<usize>,
}

fn stored_entry_choices(rule: &Value) -> Vec<(String, String)> {
    if rule["kind"].as_str() != Some("replacementEffect")
        || rule["event"]["kind"].as_str() != Some("wouldEnterBattlefield")
        || rule["event"]["object"]["kind"].as_str() != Some("self")
    {
        return Vec::new();
    }
    let stored = rule["replacement"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|operation| operation["kind"].as_str() == Some("storeDecision"))
        .filter_map(|operation| operation["decisionId"].as_str())
        .collect::<Vec<_>>();
    rule["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|decision| {
            let id = decision["id"].as_str()?;
            let kind = decision["kind"].as_str()?;
            stored
                .contains(&id)
                .then(|| (kind.to_string(), id.to_string()))
        })
        .collect()
}

fn count_kind_with(value: &Value, kind: &str, field: &str, id: &str) -> usize {
    let own =
        usize::from(value["kind"].as_str() == Some(kind) && value[field].as_str() == Some(id));
    own + match value {
        Value::Object(values) => values
            .values()
            .map(|value| count_kind_with(value, kind, field, id))
            .sum(),
        Value::Array(values) => values
            .iter()
            .map(|value| count_kind_with(value, kind, field, id))
            .sum(),
        _ => 0,
    }
}

/// The predicate that reads a value of the producing choice: `of the chosen
/// type` over a stored card type is a card-type predicate.
fn bound_reference_kind(reference: &ChoiceReference, producer_kind: &str) -> &'static str {
    if reference.reference_kind == "chosenCreatureType" && producer_kind == "chooseCardType" {
        "chosenCardType"
    } else {
        reference.reference_kind
    }
}

fn rebind(value: &mut Value, reference: &ChoiceReference, decision_id: &str, bound_kind: &str) {
    if value["kind"].as_str() == Some(reference.reference_kind)
        && value["decisionId"].as_str() == Some(reference.resolution_id)
    {
        value["kind"] = Value::String(bound_kind.to_string());
        value["decisionId"] = Value::String(decision_id.to_string());
        return;
    }
    match value {
        Value::Object(values) => values
            .values_mut()
            .for_each(|value| rebind(value, reference, decision_id, bound_kind)),
        Value::Array(values) => values
            .iter_mut()
            .for_each(|value| rebind(value, reference, decision_id, bound_kind)),
        _ => {}
    }
}

/// The decision id a card name chosen by the source's own enter trigger is
/// stored under on the permanent, as an entry replacement's choice is.
const ENTRY_TRIGGER_CARD_NAME_DECISION: &str = "chosenCardName";

/// `When this land enters, choose a land card name.` (CR 603.6a, 607.2):
/// a trigger of the source's own entry whose program chooses one card name
/// it does not read itself. Its choice outlives the resolution only when
/// another ability of the face reads `the chosen name`; it is then stored
/// on the permanent (`persistOn: self`), so those abilities read it for as
/// long as the permanent stays. Before the trigger resolves, no object has
/// the chosen name.
fn is_entry_trigger_name_choice(rule: &Value) -> bool {
    rule["kind"].as_str() == Some("triggeredAbility")
        && rule["event"]["kind"].as_str() == Some("enterBattlefield")
        && rule["event"]["object"]["kind"].as_str() == Some("self")
        && rule.get("condition").is_none_or(Value::is_null)
        && count_kind_with(rule, "chooseCardName", "id", RESOLUTION_CARD_NAME_DECISION) == 1
        && count_kind_with(
            rule,
            "chosenCardName",
            "decisionId",
            RESOLUTION_CARD_NAME_DECISION,
        ) == 0
        && rule["effects"].as_array().is_some_and(|effects| {
            effects.iter().any(|effect| {
                effect["kind"].as_str() == Some("chooseCardName")
                    && effect["id"].as_str() == Some(RESOLUTION_CARD_NAME_DECISION)
                    && effect.get("persistOn").is_none()
            })
        })
}

/// Stores the trigger's top-level card-name choice on its source.
fn persist_entry_trigger_name_choice(rule: &mut Value) {
    if let Some(effects) = rule["effects"].as_array_mut() {
        for effect in effects.iter_mut().filter(|effect| {
            effect["kind"].as_str() == Some("chooseCardName")
                && effect["id"].as_str() == Some(RESOLUTION_CARD_NAME_DECISION)
        }) {
            effect["id"] = Value::String(ENTRY_TRIGGER_CARD_NAME_DECISION.to_string());
            effect["persistOn"] = json!({ "kind": "self" });
        }
    }
}

/// Binds each face's chosen-value references to the choice its entry
/// replacement stores, or the card name its own enter trigger chooses,
/// when that producer is unique.
pub(crate) fn bind_entry_choices(abilities: &mut [ParsedOracleAbility]) {
    let mut stored = abilities
        .iter()
        .filter(|ability| ability.status == "canonical")
        .filter_map(|ability| Some((ability.source.face_id.clone(), ability.rule.as_ref()?)))
        .flat_map(|(face_id, rule)| {
            stored_entry_choices(rule)
                .into_iter()
                .map(move |(kind, decision_id)| StoredEntryChoice {
                    face_id: face_id.clone(),
                    kind,
                    decision_id,
                    trigger: None,
                })
        })
        .collect::<Vec<_>>();
    stored.extend(
        abilities
            .iter()
            .enumerate()
            .filter(|(_, ability)| ability.status == "canonical")
            .filter(|(_, ability)| {
                ability
                    .rule
                    .as_ref()
                    .is_some_and(is_entry_trigger_name_choice)
            })
            .map(|(index, ability)| StoredEntryChoice {
                face_id: ability.source.face_id.clone(),
                kind: "chooseCardName".to_string(),
                decision_id: ENTRY_TRIGGER_CARD_NAME_DECISION.to_string(),
                trigger: Some(index),
            }),
    );
    let mut persisted_triggers = Vec::new();
    for ability in abilities.iter_mut() {
        if ability.status != "canonical" {
            continue;
        }
        let face_id = ability.source.face_id.clone();
        let Some(rule) = ability.rule.as_mut() else {
            continue;
        };
        for reference in &CHOICE_REFERENCES {
            if count_kind_with(
                rule,
                reference.reference_kind,
                "decisionId",
                reference.resolution_id,
            ) == 0
            {
                continue;
            }
            // A rule that chooses the value itself reads its own choice.
            let produces_own = reference
                .producer_kinds
                .iter()
                .any(|kind| count_kind_with(rule, kind, "id", reference.resolution_id) > 0);
            if produces_own {
                continue;
            }
            let mut producers = stored
                .iter()
                .filter(|choice| {
                    choice.face_id == face_id
                        && reference
                            .producer_kinds
                            .iter()
                            .any(|kind| *kind == choice.kind)
                })
                .map(|choice| {
                    (
                        choice.decision_id.as_str(),
                        choice.trigger,
                        bound_reference_kind(reference, &choice.kind),
                    )
                })
                .collect::<Vec<_>>();
            producers.sort_unstable();
            producers.dedup();
            if let [(decision_id, trigger, bound_kind)] = producers.as_slice() {
                let decision_id = (*decision_id).to_string();
                rebind(rule, reference, &decision_id, bound_kind);
                persisted_triggers.extend(*trigger);
            }
        }
        // A produced stored color reads only a value stored on the source;
        // without its entry producer it would produce nothing.
        if count_kind_with(rule, "storedColor", "decisionId", RESOLUTION_COLOR_DECISION) > 0
            || count_kind_with(
                rule,
                "setStoredColor",
                "decisionId",
                RESOLUTION_COLOR_DECISION,
            ) > 0
        {
            reject_unbound_stored_color(ability);
            continue;
        }
        // The chosen player and the chosen number have no resolution
        // producer: left unbound, they would denote nothing.
        for (reference_kind, reference_id, state, noun) in [
            (
                "storedPlayer",
                ENTRY_PLAYER_REFERENCE,
                "binding.chosen-player.entry-source",
                "player",
            ),
            (
                "controlledByChosenPlayer",
                ENTRY_PLAYER_REFERENCE,
                "binding.chosen-player.entry-source",
                "player",
            ),
            (
                "chosenNumber",
                ENTRY_NUMBER_REFERENCE,
                "binding.chosen-number.entry-source",
                "number",
            ),
        ] {
            let unbound = ability.rule.as_ref().is_some_and(|rule| {
                count_kind_with(rule, reference_kind, "decisionId", reference_id) > 0
            });
            if unbound {
                reject_unbound_entry_value(ability, state, noun);
            }
        }
    }
    // `Spells with the chosen name ...`, `Activated abilities of sources
    // with the chosen name ...` read the name stored on their source
    // directly (`storedDecision`); they make the trigger's choice stored
    // too, when no entry replacement of the face also stores a name.
    for choice in stored.iter().filter(|choice| choice.trigger.is_some()) {
        let same_face = |ability: &&ParsedOracleAbility| {
            ability.status == "canonical" && ability.source.face_id == choice.face_id
        };
        let reads_stored_name = abilities.iter().filter(same_face).any(|ability| {
            ability.rule.as_ref().is_some_and(|rule| {
                count_kind_with(
                    rule,
                    "storedDecision",
                    "decisionId",
                    ENTRY_TRIGGER_CARD_NAME_DECISION,
                ) > 0
            })
        });
        let other_producer = stored.iter().any(|other| {
            other.trigger != choice.trigger
                && other.face_id == choice.face_id
                && other.kind == "chooseCardName"
        });
        if reads_stored_name && !other_producer {
            persisted_triggers.extend(choice.trigger);
        }
    }
    persisted_triggers.sort_unstable();
    persisted_triggers.dedup();
    for index in persisted_triggers {
        if let Some(rule) = abilities[index].rule.as_mut() {
            persist_entry_trigger_name_choice(rule);
        }
    }
}

fn reject_unbound_entry_value(ability: &mut ParsedOracleAbility, state: &str, noun: &str) {
    let source_span_end = ability.source.text.len();
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.iterations.clear();
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_context_binding_failure".to_string(),
        message: format!(
            "The chosen {noun} is the {noun} the permanent stored as it entered; this face has no unique `As ... enters` choice of a {noun}."
        ),
        severity: "unsupported".to_string(),
        automaton: Some("card-context-binding".to_string()),
        state: Some(state.to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(source_span_end),
        expected: Some(format!(
            "exactly one entry replacement of the same face that stores a chosen {noun}"
        )),
        found: Some(format!("the chosen {noun}")),
        trace: Vec::new(),
        owner: None,
    });
}

fn reject_unbound_stored_color(ability: &mut ParsedOracleAbility) {
    let source_span_end = ability.source.text.len();
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.iterations.clear();
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_context_binding_failure".to_string(),
        message: "The chosen color (mana of it, or a color it sets) reads the color its source stored as it entered; this face has no unique `As ... enters, choose a color` producer.".to_string(),
        severity: "unsupported".to_string(),
        automaton: Some("card-context-binding".to_string()),
        state: Some("binding.chosen-color.entry-source".to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(source_span_end),
        expected: Some(
            "exactly one entry replacement of the same face that stores a chosen color"
                .to_string(),
        ),
        found: Some("the chosen color".to_string()),
        trace: Vec::new(),
        owner: None,
    });
}

#[cfg(test)]
#[path = "entry_choice_binding_tests.rs"]
mod tests;
