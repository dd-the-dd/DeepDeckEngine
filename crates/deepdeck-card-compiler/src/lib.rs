//! The Oracle card compiler: Oracle text to the engine's executable card
//! definitions.
//!
//! It joins the parser (`deepdeck-oracle`) and the engine's executability
//! checks, and provides `OracleCardSource`, the `CardDefinitionSource` that
//! compiles named cards, tokens and dungeons from Oracle text. The first
//! compilation in a process installs it as the process's card source unless
//! the process already chose one (`install_oracle_card_source`).

pub mod game_piece_artifact;

use deepdeck_card_catalog::{named_card_printing, named_token_printing, spellbook_card_names};
use deepdeck_engine_runtime::engine::rule_is_executable;
use deepdeck_engine_state::CardDefinition;
use deepdeck_engine_state::card_source::{CardDefinitionSource, install_card_definition_source};
use deepdeck_engine_state::printed_counter_value;
use deepdeck_oracle::oracle::{
    CardPartRole, CardStructureKind, OracleCardParseRequest, OracleCardParseResult,
    ParsedOracleAbility, keyword_expansion_rules, parse_oracle_card, plan_card_structure,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableCardInput {
    pub id: String,
    #[serde(default)]
    pub face_id: Option<String>,
    #[serde(default)]
    pub is_token: bool,
    #[serde(default)]
    pub is_game_piece: bool,
    #[serde(default)]
    pub is_sideboard: bool,
    #[serde(default)]
    pub power: Option<String>,
    #[serde(default)]
    pub toughness: Option<String>,
    pub oracle: OracleCardParseRequest,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableCardCompilation {
    pub card: CardDefinition,
    pub parser_status: String,
    pub engine_status: String,
    pub canonical_ability_count: usize,
    pub unsupported_ability_count: usize,
    pub executable_rule_count: usize,
    pub unexecutable_rule_count: usize,
    pub parser_result: OracleCardParseResult,
}

/// The `CardDefinitionSource` that compiles definitions from Oracle text.
#[derive(Clone, Copy, Debug, Default)]
pub struct OracleCardSource;

impl CardDefinitionSource for OracleCardSource {
    fn name(&self) -> &'static str {
        "oracle-compiler"
    }

    fn compile_named_token_definition(&self, name: &str) -> Result<Option<CardDefinition>, String> {
        compile_named_token_definition(name)
    }

    fn compile_named_card_definition(&self, name: &str) -> Result<Option<CardDefinition>, String> {
        compile_named_card_definition(name)
    }

    fn compile_related_token_definition(
        &self,
        token: &Value,
    ) -> Result<Option<CardDefinition>, String> {
        compile_related_token_definition(token)
    }

    fn builtin_dungeon_definitions(&self) -> Result<&[CardDefinition], String> {
        builtin_dungeon_definitions()
    }

    fn spellbook_card_names(&self, book: &str) -> Result<Option<Vec<String>>, String> {
        Ok(spellbook_card_names(book).map(<[String]>::to_vec))
    }
}

/// Install `OracleCardSource` as the process's card source, unless the
/// process already installed one (which then stays).
pub fn install_oracle_card_source() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = install_card_definition_source(Arc::new(OracleCardSource));
    });
}

/// Canonical outside-game pieces, compiled once with the ordinary Oracle path.
/// No network, mutable card catalog or user deck edit is needed to venture.
pub fn builtin_dungeon_definitions() -> Result<&'static [CardDefinition], String> {
    static DUNGEONS: OnceLock<Result<Vec<CardDefinition>, String>> = OnceLock::new();
    DUNGEONS
        .get_or_init(|| {
            deepdeck_card_catalog::builtin_dungeon_printings()?
                .into_iter()
                .map(|(name, printing)| {
                    let compiled = compile_playable_card(PlayableCardInput {
                        id: format!("builtin-dungeon:{}", printing.collector_number),
                        face_id: None,
                        is_token: false,
                        is_game_piece: true,
                        is_sideboard: false,
                        power: None,
                        toughness: None,
                        oracle: OracleCardParseRequest {
                            card_name: name.to_string(),
                            type_line: printing.type_line.clone().unwrap_or_default(),
                            mana_cost: None,
                            oracle_text: printing.oracle_text.clone(),
                            layout: None,
                            faces: Vec::new(),
                        },
                    })?;
                    if compiled.unsupported_ability_count != 0
                        || compiled.unexecutable_rule_count != 0
                        || !compiled
                            .card
                            .rules
                            .iter()
                            .any(|rule| rule["kind"] == "dungeonRoom")
                    {
                        return Err(format!(
                            "Embedded dungeon {name} could not be compiled completely"
                        ));
                    }
                    Ok(compiled.card)
                })
                .collect()
        })
        .as_ref()
        .map(|values| values.as_slice())
        .map_err(Clone::clone)
}

fn compile_token_oracle_definition(
    name: &str,
    type_line: String,
    mana_cost: Option<String>,
    oracle_text: Option<String>,
    layout: Option<String>,
    power: Option<String>,
    toughness: Option<String>,
) -> Result<CardDefinition, String> {
    let catalog_input = oracle_text
        .clone()
        .map(|oracle| (type_line.clone(), oracle));
    let compiled = compile_playable_card(PlayableCardInput {
        id: format!("token:{}", name.trim().to_lowercase()),
        face_id: None,
        is_token: true,
        is_game_piece: true,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line,
            mana_cost,
            oracle_text,
            layout,
            faces: Vec::new(),
        },
    })?;
    let mut card = compiled.card;
    // A token's printed text that the card grammar leaves incomplete is still
    // compiled by the shared token compiler that also builds the parser-free
    // runtime artifact (for example Map's exploration program). The token is
    // never created with a silently missing printed ability when that
    // compiler covers the complete text.
    if (compiled.unsupported_ability_count != 0 || compiled.unexecutable_rule_count != 0)
        && let Some(rules) = catalog_input.and_then(|(type_line, oracle)| {
            deepdeck_oracle::oracle::compile_named_token_catalog_rules(name, &type_line, &oracle)
        })
        && rules.iter().all(rule_is_executable)
    {
        card.rules = rules;
    }
    Ok(card)
}

pub fn compile_named_token_definition(name: &str) -> Result<Option<CardDefinition>, String> {
    let Some(printing) = named_token_printing(name)? else {
        return Ok(None);
    };
    let type_line = printing
        .type_line
        .clone()
        .unwrap_or_else(|| format!("Token - {name}"));
    let mut definition = compile_token_oracle_definition(
        name,
        type_line,
        printing.mana_cost.clone(),
        printing.oracle_text.clone(),
        printing.layout.clone(),
        printing.power.clone(),
        printing.toughness.clone(),
    )?;
    definition.rules.extend(printing.color_indicator_rule());
    Ok(Some(definition))
}

pub fn compile_named_card_definition(name: &str) -> Result<Option<CardDefinition>, String> {
    let Some(printing) = named_card_printing(name)? else {
        return Ok(None);
    };
    let type_line = printing
        .type_line
        .clone()
        .ok_or_else(|| format!("catalog card {name} has no type line"))?;
    Ok(Some(
        compile_playable_card(PlayableCardInput {
            id: format!(
                "conjured:{}:{}",
                printing.set_code, printing.collector_number
            ),
            face_id: None,
            is_token: false,
            is_game_piece: true,
            is_sideboard: false,
            power: printing.power.clone(),
            toughness: printing.toughness.clone(),
            oracle: OracleCardParseRequest {
                card_name: name.to_string(),
                type_line,
                mana_cost: printing.mana_cost.clone(),
                oracle_text: printing.oracle_text.clone(),
                layout: printing.layout.clone(),
                faces: printing
                    .faces
                    .clone()
                    .and_then(|faces| serde_json::from_value(Value::Array(faces)).ok())
                    .unwrap_or_default(),
            },
        })?
        .card,
    ))
}

pub fn compile_related_token_definition(token: &Value) -> Result<Option<CardDefinition>, String> {
    let Some(name) = token
        .get("displayName")
        .or_else(|| token.get("name"))
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
    else {
        return Ok(None);
    };
    let Some(type_line) = token
        .get("typeLine")
        .and_then(Value::as_str)
        .filter(|type_line| !type_line.trim().is_empty())
    else {
        return Ok(None);
    };
    let mut definition = compile_token_oracle_definition(
        name,
        type_line.to_string(),
        token
            .get("manaCost")
            .and_then(Value::as_str)
            .map(str::to_string),
        token
            .get("oracleText")
            .and_then(Value::as_str)
            .map(str::to_string),
        Some("token".to_string()),
        token
            .get("power")
            .and_then(Value::as_str)
            .map(str::to_string),
        token
            .get("toughness")
            .and_then(Value::as_str)
            .map(str::to_string),
    )?;
    if let Some(printing_identity) = token
        .get("scryfallId")
        .or_else(|| token.get("printingId"))
        .or_else(|| token.get("id"))
        .and_then(Value::as_str)
        .filter(|identity| !identity.trim().is_empty())
    {
        definition.id = printing_identity.to_string();
    }
    Ok(Some(definition))
}

/// The spell part linked to the selected primary part, with the rule kind that
/// carries it: a prepare spell (`prepareSpell`), an Adventure
/// (`adventureSpell`, CR 716) or an Omen (`omenSpell`, CR 721). Other
/// layouts link no spell part.
fn linked_spell_face_id<'a>(
    parser_result: &'a OracleCardParseResult,
    selected_face_id: Option<&str>,
) -> Option<(&'a str, &'static str)> {
    let structure = parser_result.card_structure.as_ref()?;
    let (spell_role, rule_kind) = match structure.kind {
        CardStructureKind::Preparation => (CardPartRole::PreparedSpell, "prepareSpell"),
        CardStructureKind::Adventure => (CardPartRole::AdventureSpell, "adventureSpell"),
        CardStructureKind::Omen => (CardPartRole::OmenSpell, "omenSpell"),
        _ => return None,
    };
    let primary = structure
        .parts
        .iter()
        .find(|part| part.role == CardPartRole::Primary)?;
    let spell = structure
        .parts
        .iter()
        .find(|part| part.role == spell_role)?;
    (selected_face_id == primary.face_id.as_deref())
        .then_some(spell.face_id.as_deref())
        .flatten()
        .map(|face_id| (face_id, rule_kind))
}

fn has_intrinsic_basic_land_mana_ability(type_line: &str) -> bool {
    let words = || {
        type_line
            .split(|character: char| !character.is_ascii_alphabetic())
            .filter(|word| !word.is_empty())
    };
    words().any(|word| word.eq_ignore_ascii_case("land"))
        && words().any(|word| {
            ["plains", "island", "swamp", "mountain", "forest"]
                .iter()
                .any(|subtype| word.eq_ignore_ascii_case(subtype))
        })
}

fn is_intrinsic_basic_land_mana_reminder(type_line: &str, ability: &ParsedOracleAbility) -> bool {
    if !matches!(
        ability.ability_type.as_str(),
        "activatedAbility" | "manaAbility"
    ) || !has_intrinsic_basic_land_mana_ability(type_line)
    {
        return false;
    }
    let text = ability.source.text.trim();
    let normalized = text.to_ascii_lowercase();
    text.starts_with('(')
        && text.ends_with(')')
        && normalized.contains("{t}")
        && normalized.contains(": add ")
}

/// The playable rules of one parsed ability. A template keyword expands into
/// the rules of its definition (`keyword_expansion_rules`).
fn playable_rules_for_ability(ability: &ParsedOracleAbility, type_line: &str) -> Vec<Value> {
    if is_intrinsic_basic_land_mana_reminder(type_line, ability) {
        return Vec::new();
    }
    ability
        .rule
        .as_ref()
        .map(keyword_expansion_rules)
        .unwrap_or_default()
}

/// The rules of a modal double-faced card's faces the engine cannot run.
/// The faces travel inside one marker that holds only their executable
/// rules (`playable_rules_for_face`), so the omission is counted here: a
/// card with a rule left out is never reported as fully executable.
pub fn unexecutable_modal_face_rule_count(parser_result: &OracleCardParseResult) -> usize {
    if parser_result
        .card_structure
        .as_ref()
        .is_none_or(|structure| structure.kind != CardStructureKind::ModalDoubleFaced)
    {
        return 0;
    }
    parser_result
        .context
        .faces
        .iter()
        .flat_map(|face| {
            parser_result
                .abilities
                .iter()
                .filter(|ability| ability.source.face_id.as_deref() == Some(face.id.as_str()))
                .flat_map(|ability| playable_rules_for_ability(ability, &face.type_line))
        })
        .filter(|rule| !rule_is_executable(rule))
        .count()
}

pub fn playable_rules_for_face(
    parser_result: &OracleCardParseResult,
    selected_face_id: Option<&str>,
) -> Vec<Value> {
    install_oracle_card_source();
    let Some(structure) = parser_result.card_structure.as_ref() else {
        return Vec::new();
    };
    if structure.kind == CardStructureKind::ModalDoubleFaced {
        return vec![json!({
            "kind": "rulesMarker",
            "text": "Modal double-faced card faces.",
            "splitFaces": parser_result.context.faces.iter().map(|face| json!({
                "id": face.id,
                "name": face.name,
                "typeLine": face.type_line,
                "manaCost": face.mana_cost.as_deref().unwrap_or_default(),
                "oracleText": face.oracle_text,
                "power": face.power,
                "toughness": face.toughness,
                "loyalty": face.loyalty,
                "rules": parser_result.abilities.iter()
                    .filter(|ability| ability.source.face_id.as_deref() == Some(face.id.as_str()))
                    .flat_map(|ability| playable_rules_for_ability(ability, &face.type_line))
                    .filter(rule_is_executable)
                    .collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })];
    }

    if structure.kind == CardStructureKind::Rooms {
        return parser_result
            .context
            .faces
            .iter()
            .enumerate()
            .flat_map(|(door_index, face)| {
                parser_result
                    .abilities
                    .iter()
                    .filter(move |ability| {
                        ability.source.face_id.as_deref() == Some(face.id.as_str())
                    })
                    .flat_map(|ability| playable_rules_for_ability(ability, &face.type_line))
                    .map(move |mut rule| {
                        if rule["kind"].as_str() != Some("rulesMarker") {
                            rule["roomDoorIndex"] = Value::from(door_index as u64);
                        }
                        rule
                    })
            })
            .collect();
    }

    if structure.kind == CardStructureKind::Split {
        return vec![json!({
            "kind": "rulesMarker",
            "text": "Split card faces.",
            "splitFaces": parser_result.context.faces.iter().map(|face| json!({
                "id": face.id,
                "name": face.name,
                "typeLine": face.type_line,
                "manaCost": face.mana_cost.as_deref().unwrap_or_default(),
                "oracleText": face.oracle_text,
                "power": face.power,
                "toughness": face.toughness,
                "rules": parser_result.abilities.iter()
                    .filter(|ability| ability.source.face_id.as_deref() == Some(face.id.as_str()))
                    .flat_map(|ability| playable_rules_for_ability(ability, &face.type_line))
                    .collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })];
    }

    if matches!(
        structure.kind,
        CardStructureKind::Flip | CardStructureKind::Transform
    ) && selected_face_id
        == parser_result
            .context
            .faces
            .first()
            .map(|face| face.id.as_str())
    {
        let mut rules = parser_result
            .context
            .faces
            .iter()
            .enumerate()
            .flat_map(|(face_index, face)| {
                parser_result
                    .abilities
                    .iter()
                    .filter(move |ability| {
                        ability.source.face_id.as_deref() == Some(face.id.as_str())
                    })
                    .flat_map(|ability| playable_rules_for_ability(ability, &face.type_line))
                    .map(move |mut rule| {
                        rule["activeFaceIndex"] = Value::from(face_index as u64);
                        rule
                    })
            })
            .collect::<Vec<_>>();
        rules.push(json!({
            "kind": "rulesMarker",
            "text": "Transformable card faces.",
            "transformFaces": parser_result.context.faces.iter().map(|face| json!({
                "id": face.id,
                "name": face.name,
                "typeLine": face.type_line,
                "manaCost": face.mana_cost.as_deref().unwrap_or_default(),
                "oracleText": face.oracle_text,
                "power": face.power,
                "toughness": face.toughness,
                "loyalty": face.loyalty,
            })).collect::<Vec<_>>(),
        }));
        return rules;
    }

    let selected_type_line = selected_face_id
        .and_then(|face_id| {
            parser_result
                .context
                .faces
                .iter()
                .find(|face| face.id == face_id)
                .map(|face| face.type_line.as_str())
        })
        .unwrap_or(parser_result.context.type_line.as_str());
    let mut rules = parser_result
        .abilities
        .iter()
        .filter(|ability| ability.source.face_id.as_deref() == selected_face_id)
        .flat_map(|ability| playable_rules_for_ability(ability, selected_type_line))
        .collect::<Vec<_>>();

    let Some((spell_face_id, rule_kind)) = linked_spell_face_id(parser_result, selected_face_id)
    else {
        return rules;
    };
    let Some(spell_face) = parser_result
        .context
        .faces
        .iter()
        .find(|face| face.id == spell_face_id)
    else {
        return rules;
    };
    let spell_rules = parser_result
        .abilities
        .iter()
        .filter(|ability| ability.source.face_id.as_deref() == Some(spell_face_id))
        .flat_map(|ability| playable_rules_for_ability(ability, &spell_face.type_line))
        .collect::<Vec<_>>();
    rules.push(json!({
        "kind": rule_kind,
        "spell": {
            "id": spell_face.id,
            "name": spell_face.name,
            "typeLine": spell_face.type_line,
            "manaCost": spell_face.mana_cost.as_deref(),
            "rules": spell_rules,
        }
    }));
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_single_face(type_line: &str, oracle_text: &str) -> OracleCardParseResult {
        parse_oracle_card(OracleCardParseRequest {
            card_name: "Test Land".to_string(),
            type_line: type_line.to_string(),
            mana_cost: None,
            oracle_text: Some(oracle_text.to_string()),
            layout: None,
            faces: Vec::new(),
        })
    }

    /// An unread ability of the face that is not selected still leaves the
    /// card partly read.
    #[test]
    fn an_unread_other_face_is_never_reported_as_fully_read() {
        let face = |id: &str, text: &str| deepdeck_oracle::oracle::OracleCardFace {
            id: id.to_string(),
            name: format!("Face {id}"),
            type_line: "Creature — Human".to_string(),
            mana_cost: None,
            oracle_text: text.to_string(),
            power: Some("1".to_string()),
            toughness: Some("1".to_string()),
            loyalty: None,
        };
        for layout in ["transform", "modal_dfc"] {
            for (back, status) in [
                ("Flying", "executable"),
                ("Frobnicate every zorble twice.", "incomplete"),
            ] {
                let compiled = compile_playable_card(PlayableCardInput {
                    id: "two-faces".to_string(),
                    face_id: Some("front".to_string()),
                    is_token: false,
                    is_game_piece: false,
                    is_sideboard: false,
                    power: None,
                    toughness: None,
                    oracle: OracleCardParseRequest {
                        card_name: "Face front // Face back".to_string(),
                        type_line: "Creature — Human // Creature — Human".to_string(),
                        mana_cost: None,
                        oracle_text: None,
                        layout: Some(layout.to_string()),
                        faces: vec![face("front", "Vigilance"), face("back", back)],
                    },
                })
                .expect("the card compiles");
                assert_eq!(compiled.engine_status, status, "{layout}: {back}");
            }
        }
    }

    #[test]
    fn intrinsic_basic_land_mana_reminder_is_not_a_playable_rule() {
        let parser_result = parse_single_face("Basic Land — Island", "({T}: Add {U}.)");

        assert!(
            parser_result
                .abilities
                .iter()
                .any(|ability| ability.rule.is_some())
        );
        assert!(
            playable_rules_for_face(&parser_result, None).is_empty(),
            "{:#?}",
            parser_result.abilities
        );
    }

    #[test]
    fn typed_dual_land_mana_reminder_is_not_a_playable_rule() {
        let parser_result = parse_single_face("Land — Island Forest", "({T}: Add {U} or {G}.)");

        assert!(
            parser_result
                .abilities
                .iter()
                .any(|ability| ability.rule.is_some())
        );
        assert!(
            playable_rules_for_face(&parser_result, None).is_empty(),
            "{:#?}",
            parser_result.abilities
        );
    }

    #[test]
    fn explicit_mana_ability_on_untyped_land_remains_playable() {
        let parser_result = parse_single_face("Land", "{T}: Add {C}.");

        assert!(!playable_rules_for_face(&parser_result, None).is_empty());
    }
}

/// CR 306.5b, 306.5d: a planeswalker's printed loyalty is the number of
/// loyalty counters it enters with. The engine reads it from this marker
/// (`startingLoyalty`) as the permanent enters, a printed `X` included. A
/// missing value adds none, and the engine then refuses the card. A transforming card states each face's loyalty with its
/// faces instead, so its definition gets no marker here.
pub fn starting_loyalty_marker(type_line: &str, loyalty: Option<&str>) -> Option<Value> {
    let loyalty = printed_counter_value(loyalty?)?;
    type_line
        .to_ascii_lowercase()
        .contains("planeswalker")
        .then(|| {
            json!({
                "kind": "rulesMarker",
                "text": "Starting loyalty",
                "startingLoyalty": loyalty,
            })
        })
}

/// Adds the printed starting loyalty to a compiled rule list, unless the
/// list already states one or carries transforming faces.
pub fn add_starting_loyalty_marker(rules: &mut Vec<Value>, type_line: &str, loyalty: Option<&str>) {
    if rules
        .iter()
        .any(|rule| rule.get("startingLoyalty").is_some() || rule["transformFaces"].is_array())
    {
        return;
    }
    rules.extend(starting_loyalty_marker(type_line, loyalty));
}

pub fn compile_playable_card(input: PlayableCardInput) -> Result<PlayableCardCompilation, String> {
    install_oracle_card_source();
    // Fail before selecting a partial face or accepting an empty rule vector.
    let structure = plan_card_structure(&input.oracle)
        .map_err(|failure| format!("{}: {}", failure.code, failure.message))?;
    // A linked spell part (an Adventure, CR 716.2; an Omen, CR 721.1; a
    // prepare spell) is cast
    // through its card, never played as a card of its own.
    if let Some(face_id) = input.face_id.as_deref()
        && structure.parts.iter().any(|part| {
            part.face_id.as_deref() == Some(face_id)
                && matches!(
                    part.role,
                    CardPartRole::AdventureSpell
                        | CardPartRole::OmenSpell
                        | CardPartRole::PreparedSpell
                )
        })
    {
        return Err(format!(
            "linked spell part is not a playable face: {face_id}; select its card's primary face"
        ));
    }
    let selected_face = if input.oracle.faces.is_empty() {
        None
    } else if let Some(face_id) = input.face_id.as_deref() {
        Some(
            input
                .oracle
                .faces
                .iter()
                .find(|face| face.id == face_id)
                .ok_or_else(|| format!("unknown playable face: {face_id}"))?,
        )
    } else {
        input.oracle.faces.first()
    };
    let selected_face_id = selected_face.map(|face| face.id.clone());
    let name = selected_face
        .map(|face| face.name.clone())
        .unwrap_or_else(|| input.oracle.card_name.clone());
    let type_line = selected_face
        .map(|face| face.type_line.clone())
        .unwrap_or_else(|| input.oracle.type_line.clone());
    let mana_cost = selected_face
        .and_then(|face| face.mana_cost.clone())
        .or_else(|| input.oracle.mana_cost.clone())
        .unwrap_or_default();
    let starting_loyalty = selected_face.and_then(|face| face.loyalty.clone());
    let power = input
        .power
        .clone()
        .or_else(|| selected_face.and_then(|face| face.power.clone()));
    let toughness = input
        .toughness
        .clone()
        .or_else(|| selected_face.and_then(|face| face.toughness.clone()));

    let parser_result = parse_oracle_card(input.oracle);
    let linked_face_id = linked_spell_face_id(&parser_result, selected_face_id.as_deref())
        .map(|(face_id, _)| face_id.to_owned());
    let selected_abilities = parser_result
        .abilities
        .iter()
        .filter(|ability| {
            parser_result
                .card_structure
                .as_ref()
                .is_some_and(|structure| {
                    matches!(
                        structure.kind,
                        CardStructureKind::Split
                            | CardStructureKind::Rooms
                            // The other face is part of the same card: a
                            // card with an unread face is not fully read.
                            | CardStructureKind::Transform
                            | CardStructureKind::Flip
                            | CardStructureKind::ModalDoubleFaced
                    )
                })
                || ability.source.face_id.as_deref() == selected_face_id.as_deref()
                || ability.source.face_id.as_deref() == linked_face_id.as_deref()
        })
        .collect::<Vec<_>>();
    let canonical_ability_count = selected_abilities
        .iter()
        .filter(|ability| ability.status == "canonical")
        .count();
    let unsupported_ability_count = selected_abilities.len() - canonical_ability_count;
    let parser_status = if unsupported_ability_count == 0 {
        "canonical"
    } else {
        "unsupported"
    }
    .to_string();
    let candidate_rules = playable_rules_for_face(&parser_result, selected_face_id.as_deref());
    let executable_rule_count = candidate_rules
        .iter()
        .filter(|rule| rule_is_executable(rule))
        .count();
    let unexecutable_rule_count = candidate_rules.len() - executable_rule_count
        + unexecutable_modal_face_rule_count(&parser_result);
    let mut rules = candidate_rules
        .into_iter()
        .filter(rule_is_executable)
        .collect::<Vec<_>>();
    add_starting_loyalty_marker(&mut rules, &type_line, starting_loyalty.as_deref());
    let engine_status = if unsupported_ability_count == 0 && unexecutable_rule_count == 0 {
        "executable"
    } else {
        "incomplete"
    }
    .to_string();

    Ok(PlayableCardCompilation {
        card: CardDefinition {
            id: input.id,
            name,
            type_line,
            is_commander: false,
            is_token: input.is_token,
            is_game_piece: input.is_game_piece,
            is_sideboard: input.is_sideboard,
            mana_cost,
            power,
            toughness,
            rules,
        },
        parser_status,
        engine_status,
        canonical_ability_count,
        unsupported_ability_count,
        executable_rule_count,
        unexecutable_rule_count,
        parser_result,
    })
}
