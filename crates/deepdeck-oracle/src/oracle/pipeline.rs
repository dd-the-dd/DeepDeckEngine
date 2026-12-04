use serde_json::Value;

use std::sync::OnceLock;

use crate::card_catalog::{named_token_names, ordinary_card_names};

use super::audit::{build_stages, iterations_for_rule, semantic_kind, unsupported_iteration};
use super::canonical::{
    CanonicalParseOutcome, compile_class_level_up_line, compose_card_rules_for_request,
    expand_keyword_template_line, parse_canonical_rule_native,
};
use super::card_structure::{
    CardPartRole, CardStructureKind, CardStructurePlan, plan_card_structure,
};
use super::contextual_binding::validate_native_contextual_bindings;
use super::model::{
    AbilitySource, OracleCardParseRequest, OracleCardParseResult, ParsedOracleAbility,
    ParserDiagnostic, ParserTransitionDiagnostic, RecognizedEntity, RecognizerProvenance,
};
use super::syntax::{
    AbilityInput, ExactNameTokenIndex, NameLinkKind, NameResolutionContext, NameResolutionFailure,
    NamedCardIndex, ResolvedNameLink, apply_class_level_requirement,
    class_level_header_from_tokens, classify_promoted_ability_from_tokens, documents,
    is_class_type_line, is_reminder_only_line, recognize_oracle_entities,
    resolve_counter_name_spans, resolve_named_token_spans, resolve_unknown_names, split_abilities,
};

const PARSER_SCHEMA_VERSION: &str = "oracle-parser/v1";

struct CatalogNamedCardIndex;

struct CatalogNamedTokenIndex;

impl NamedCardIndex for CatalogNamedTokenIndex {
    fn exact_name_ends(
        &self,
        tokens: &[super::model::RecognizedEntity],
        start: usize,
        maximum_end: usize,
    ) -> Vec<usize> {
        static INDEX: OnceLock<ExactNameTokenIndex> = OnceLock::new();
        INDEX
            .get_or_init(|| {
                ExactNameTokenIndex::from_names(named_token_names().unwrap_or_default())
            })
            .exact_name_ends(tokens, start, maximum_end)
    }
}

impl NamedCardIndex for CatalogNamedCardIndex {
    fn exact_name_ends(
        &self,
        tokens: &[super::model::RecognizedEntity],
        start: usize,
        maximum_end: usize,
    ) -> Vec<usize> {
        static INDEX: OnceLock<ExactNameTokenIndex> = OnceLock::new();
        INDEX
            .get_or_init(|| {
                let names = ordinary_card_names().unwrap_or_default();
                ExactNameTokenIndex::from_names(names)
            })
            .exact_name_ends(tokens, start, maximum_end)
    }
}

/// The entities of a registered rules text (a keyword's payload definition)
/// with its catalog token names resolved as an ability's own text is.
pub(crate) fn recognize_entities_with_named_tokens(
    text: &str,
) -> Vec<super::model::RecognizedEntity> {
    let mut entities = crate::oracle::syntax::recognize_entities(text);
    resolve_named_token_spans(&mut entities, &CatalogNamedTokenIndex);
    entities
}

pub fn parse_oracle_card(request: OracleCardParseRequest) -> OracleCardParseResult {
    parse_oracle_card_native(request)
}

/// Adds the face-local Room door identity after primitive compilation.
///
/// Ability line numbers restart on each face, so they cannot identify the left
/// or right door. The request face order is the card-level source of truth and
/// applies to both public parsing entry points.
fn apply_room_door_index(
    structure: &CardStructurePlan,
    source_face_id: Option<&str>,
    rule: &mut Value,
) {
    if rule["kind"].as_str() == Some("rulesMarker") || structure.kind != CardStructureKind::Rooms {
        return;
    }

    let Some(source_face_id) = source_face_id else {
        return;
    };
    let Some(door_index) = structure
        .parts
        .iter()
        .position(|part| part.face_id.as_deref() == Some(source_face_id))
    else {
        return;
    };

    rule["roomDoorIndex"] = Value::from(door_index as u64);
}

/// An Omen spell part is cast through its layout's own rules: on resolution
/// it is shuffled into its owner's library instead of going anywhere else. The
/// playable-card adapter does not link that part to a runtime yet, so a
/// recognized Omen part is not executable coverage and fails explicitly.
/// An Adventure part (CR 716) is linked by the adapter (`adventureSpell`) and
/// cast as the card's Adventure, and a prepared spell part (`prepareSpell`) is
/// cast as a copy, so both stay canonical.
fn reject_parts_without_layout_runtime(
    structure: &CardStructurePlan,
    abilities: &mut [ParsedOracleAbility],
) {
    for ability in abilities
        .iter_mut()
        .filter(|ability| ability.status == "canonical")
    {
        let Some(face_id) = ability.source.face_id.as_deref() else {
            continue;
        };
        let role = structure
            .parts
            .iter()
            .find(|part| part.face_id.as_deref() == Some(face_id))
            .map(|part| part.role);
        if role != Some(CardPartRole::OmenSpell) {
            continue;
        }
        ability.status = "unsupported".to_string();
        ability.rule = None;
        ability.diagnostics.push(ParserDiagnostic {
            code: "card_layout_runtime_missing".to_string(),
            message: "This Omen spell part is shuffled into its owner's library on resolution, a layout rule the engine does not implement yet."
                .to_string(),
            severity: "unsupported".to_string(),
            automaton: Some("card-face-factory".to_string()),
            state: Some("card-structure.omen-runtime".to_string()),
            token_index: None,
            span_start: None,
            span_end: None,
            expected: Some("a runtime for the Omen layout's resolution rule".to_string()),
            found: None,
            trace: Vec::new(),
            owner: None,
        });
    }
}

fn native_failure_kind(
    input: &AbilityInput<'_>,
    promoted_kind: Option<&'static str>,
) -> &'static str {
    if let Some(kind) = promoted_kind {
        return kind;
    }
    let starts_with_source_name = input.name_links.iter().any(|link| {
        link.token_start == 0
            && matches!(
                link.kind,
                NameLinkKind::CurrentCard | NameLinkKind::CurrentFace
            )
    });
    if !starts_with_source_name
        && input
            .tokens
            .first()
            .is_some_and(|token| token.token_type == "keywordWord")
    {
        return "keywordAbility";
    }
    if input
        .face_type_line
        .split(|character: char| !character.is_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case("instant") || part.eq_ignore_ascii_case("sorcery"))
    {
        return "spellAbility";
    }
    "staticAbility"
}

/// The shared token stream of one ability text with its resolved names.
struct PreparedAbility {
    entities: Vec<RecognizedEntity>,
    name_links: Vec<ResolvedNameLink>,
    name_resolution_failure: Option<NameResolutionFailure>,
}

fn prepare_ability(
    text: &str,
    mut entities: Vec<RecognizedEntity>,
    name_context: &NameResolutionContext,
    named_cards: &CatalogNamedCardIndex,
    named_tokens: &CatalogNamedTokenIndex,
) -> PreparedAbility {
    resolve_named_token_spans(&mut entities, named_tokens);
    resolve_counter_name_spans(&mut entities);
    let (name_links, name_resolution_failure) =
        match resolve_unknown_names(text, &entities, name_context, named_cards) {
            Ok(resolution) => (resolution.resolved, None),
            Err(failure) => (failure.resolved.clone(), Some(failure)),
        };
    PreparedAbility {
        entities,
        name_links,
        name_resolution_failure,
    }
}

/// The labeled spell paragraph `paragraph` read as the continuation of the
/// spell paragraph `previous` (CR 207.2c: its label has no rules meaning;
/// CR 608.2c: one spell's instructions in written order). `None` unless the
/// joined text is one canonical spell ability.
#[allow(clippy::too_many_arguments)]
fn compile_continued_spell_paragraph(
    face_name: &str,
    face_type_line: &str,
    previous: &ParsedOracleAbility,
    paragraph: &AbilitySource,
    body_offset: usize,
    ability_index: usize,
    name_context: &NameResolutionContext,
    named_cards: &CatalogNamedCardIndex,
    named_tokens: &CatalogNamedTokenIndex,
    card_structure: &CardStructurePlan,
) -> Option<ParsedOracleAbility> {
    let body = paragraph.text.get(body_offset..)?.trim_start();
    let source = AbilitySource {
        face_id: previous.source.face_id.clone(),
        text: format!("{} {body}", previous.source.text.trim_end()),
        line_start: previous.source.line_start,
        line_end: paragraph.line_end,
    };
    let PreparedAbility {
        entities,
        name_links,
        name_resolution_failure,
    } = prepare_ability(
        &source.text,
        recognize_oracle_entities(&source.text),
        name_context,
        named_cards,
        named_tokens,
    );
    let input = AbilityInput {
        face_name,
        face_type_line,
        source: &source,
        tokens: &entities,
        name_links: &name_links,
        name_resolution_failure: name_resolution_failure.as_ref(),
    };
    let kind = classify_promoted_ability_from_tokens(&input);
    let CanonicalParseOutcome::Parsed {
        mut draft,
        recognizer,
    } = parse_canonical_rule_native(&input, kind)
    else {
        return None;
    };
    let ability_type = semantic_kind(&draft.rule)?.to_string();
    if ability_type != "spellAbility" {
        return None;
    }
    apply_room_door_index(card_structure, source.face_id.as_deref(), &mut draft.rule);
    let iterations = iterations_for_rule(&input, ability_index, &ability_type, &draft);
    Some(ParsedOracleAbility {
        source,
        ability_type,
        status: "canonical".to_string(),
        recognizer,
        rule: Some(draft.rule),
        entities,
        iterations,
        diagnostics: Vec::new(),
    })
}

/// A band line whose meaning is structural rather than an ability: an empty
/// body after its introducer, or a printed power/toughness box (CR 711.2,
/// 722.2b). Any other band line is compiled by the ordinary parser.
fn compile_band_structural_line(
    source: AbilitySource,
    body: &super::band_gate::BandBody,
) -> Option<ParsedOracleAbility> {
    use super::band_gate::{BandPowerToughness, band_power_toughness, empty_band_body_diagnostic};
    let entities = recognize_oracle_entities(&source.text);
    let (status, rule, diagnostics) = if source.text.trim().is_empty() {
        ("unsupported", None, vec![empty_band_body_diagnostic(body)])
    } else {
        match band_power_toughness(&source.text, body) {
            BandPowerToughness::NotPowerToughness => return None,
            BandPowerToughness::Rule(rule) => ("canonical", Some(rule), Vec::new()),
            BandPowerToughness::Unsupported(diagnostic) => ("unsupported", None, vec![diagnostic]),
        }
    };
    Some(ParsedOracleAbility {
        source,
        ability_type: "staticAbility".to_string(),
        status: status.to_string(),
        recognizer: if rule.is_some() {
            RecognizerProvenance::Native
        } else {
            RecognizerProvenance::Unclaimed
        },
        rule,
        entities,
        iterations: Vec::new(),
        diagnostics,
    })
}

/// Compiles exclusively through shared token automata and primitive IR.
/// Unsupported grammar remains explicit; there is no legacy fallback.
pub fn parse_oracle_card_native(request: OracleCardParseRequest) -> OracleCardParseResult {
    let card_structure = match plan_card_structure(&request) {
        Ok(structure) => structure,
        Err(failure) => {
            let diagnostic = failure.into_diagnostic();
            return OracleCardParseResult {
                schema_version: PARSER_SCHEMA_VERSION.to_string(),
                status: "unsupported".to_string(),
                card_structure: None,
                context: request,
                abilities: Vec::new(),
                stages: vec![super::model::OracleAuditStage {
                    key: "cardStructure".to_string(),
                    title: "Card-face structure factory".to_string(),
                    status: "unsupported".to_string(),
                    items: Vec::new(),
                    abilities: Vec::new(),
                    terminal: Some(
                        serde_json::to_value(&diagnostic).expect("a parser diagnostic serializes"),
                    ),
                }],
                diagnostics: vec![diagnostic],
            };
        }
    };
    let context = request.clone();
    let legendary = |type_line: &str| {
        type_line
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("legendary"))
    };
    let name_context = NameResolutionContext::with_legendary_names(
        &request.card_name,
        legendary(&request.type_line),
        request
            .faces
            .iter()
            .map(|face| (face.name.as_str(), legendary(&face.type_line))),
    );
    let named_cards = CatalogNamedCardIndex;
    let named_tokens = CatalogNamedTokenIndex;
    let mut abilities = Vec::new();
    for document in documents(&request, &card_structure) {
        let is_class = is_class_type_line(document.face_type_line);
        let mut minimum_class_level = 1_i64;
        let sources = split_abilities(&document);
        // Band introducers are typed containers of the boundary pass: a body
        // is compiled by the ordinary parser and always carries its gate.
        let band_slots = super::band_gate::plan_band_slots(document.face_type_line, &sources);
        for (source, band_slot) in sources.into_iter().zip(band_slots) {
            let band = match band_slot {
                super::band_gate::BandSlot::Header => continue,
                super::band_gate::BandSlot::Body(body) => Some(body),
                super::band_gate::BandSlot::Outside => None,
            };
            let source = match &band {
                Some(body) => super::band_gate::band_body_source(source, body),
                None => source,
            };
            if let Some(body) = &band
                && let Some(ability) = compile_band_structural_line(source.clone(), body)
            {
                abilities.push(ability);
                continue;
            }
            let ability_index = abilities.len();
            #[cfg(feature = "automata-trace")]
            let _trace_ability = super::automata_trace::scope_ability(ability_index);
            let raw_entities = recognize_oracle_entities(&source.text);
            let announced_class_level = is_class
                .then(|| class_level_header_from_tokens(&raw_entities))
                .flatten();
            let PreparedAbility {
                entities,
                name_links,
                name_resolution_failure,
            } = prepare_ability(
                &source.text,
                raw_entities,
                &name_context,
                &named_cards,
                &named_tokens,
            );
            let input = AbilityInput {
                face_name: document.face_name,
                face_type_line: document.face_type_line,
                source: &source,
                tokens: &entities,
                name_links: &name_links,
                name_resolution_failure: name_resolution_failure.as_ref(),
            };
            let promoted_ability_kind = classify_promoted_ability_from_tokens(&input);
            let ability_kind = { promoted_ability_kind.unwrap_or("unclassifiedAbility") };
            // CR 702: a template keyword line is compiled by instantiating its
            // rules definition and running each ability through this same
            // per-ability parser, in this face's context.
            let mut compile_expanded = |text: &str| {
                let expanded_source = AbilitySource {
                    face_id: source.face_id.clone(),
                    text: text.to_string(),
                    line_start: source.line_start,
                    line_end: source.line_end,
                };
                let prepared = prepare_ability(
                    text,
                    recognize_oracle_entities(text),
                    &name_context,
                    &named_cards,
                    &named_tokens,
                );
                let expanded_input = AbilityInput {
                    face_name: document.face_name,
                    face_type_line: document.face_type_line,
                    source: &expanded_source,
                    tokens: &prepared.entities,
                    name_links: &prepared.name_links,
                    name_resolution_failure: prepared.name_resolution_failure.as_ref(),
                };
                let kind = classify_promoted_ability_from_tokens(&expanded_input);
                parse_canonical_rule_native(&expanded_input, kind)
            };
            // CR 716.2a: a Class level header is an activated ability of the
            // Class itself, compiled from its typed cost and level.
            let parse_outcome = match announced_class_level {
                Some(level) => compile_class_level_up_line(&input, level),
                None => expand_keyword_template_line(&input, &mut compile_expanded)
                    .unwrap_or_else(|| parse_canonical_rule_native(&input, promoted_ability_kind)),
            };
            // Move candidate evidence out without cloning its message/trace.
            // Normalize the owned primary into the existing failure path.
            let (parse_outcome, candidate_failure) = match parse_outcome {
                CanonicalParseOutcome::FailedWithCandidateEvidence {
                    failure,
                    candidate_failure,
                    recognizer,
                } => (
                    CanonicalParseOutcome::Failed {
                        failure,
                        recognizer,
                    },
                    Some(candidate_failure),
                ),
                other => (other, None),
            };

            // CR 207.2c, 608.2c: a labeled paragraph of a spell whose
            // reference has no antecedent of its own continues the spell
            // paragraph before it; read together, the earlier paragraph's
            // objects are its antecedents. The continuation replaces both
            // only when the whole reading succeeds; otherwise each keeps its
            // own result.
            if band.is_none()
                && let CanonicalParseOutcome::Failed { failure, .. } = &parse_outcome
                && let Some(body_offset) =
                    super::canonical::spell_paragraph_continuation(&entities, failure.state)
                && let Some(previous) = abilities.last()
                && previous.status == "canonical"
                && previous.ability_type == "spellAbility"
                && previous.source.face_id == source.face_id
                && let Some(continued) = compile_continued_spell_paragraph(
                    document.face_name,
                    document.face_type_line,
                    previous,
                    &source,
                    body_offset,
                    abilities.len() - 1,
                    &name_context,
                    &named_cards,
                    &named_tokens,
                    &card_structure,
                )
            {
                *abilities.last_mut().expect("a previous spell paragraph") = continued;
                continue;
            }

            match parse_outcome {
                CanonicalParseOutcome::Parsed {
                    mut draft,
                    recognizer,
                } => {
                    if announced_class_level.is_none() {
                        apply_class_level_requirement(&mut draft.rule, minimum_class_level);
                    }
                    if let Some(body) = &band
                        && let Err(diagnostic) =
                            super::band_gate::apply_band_gate(&mut draft.rule, body)
                    {
                        let ability_type = semantic_kind(&draft.rule)
                            .unwrap_or(ability_kind)
                            .to_string();
                        abilities.push(ParsedOracleAbility {
                            source,
                            ability_type,
                            status: "unsupported".to_string(),
                            recognizer,
                            rule: None,
                            entities,
                            iterations: Vec::new(),
                            diagnostics: vec![diagnostic],
                        });
                        continue;
                    }
                    apply_room_door_index(
                        &card_structure,
                        source.face_id.as_deref(),
                        &mut draft.rule,
                    );
                    let final_ability_kind = semantic_kind(&draft.rule)
                        .unwrap_or(ability_kind)
                        .to_string();
                    let iteration_kind = &final_ability_kind;
                    let iterations =
                        iterations_for_rule(&input, ability_index, iteration_kind, &draft);
                    abilities.push(ParsedOracleAbility {
                        source,
                        ability_type: final_ability_kind,
                        status: "canonical".to_string(),
                        recognizer,
                        rule: Some(draft.rule),
                        entities,
                        iterations,
                        diagnostics: Vec::new(),
                    });
                }
                CanonicalParseOutcome::Unsupported if is_reminder_only_line(&source.text) => {
                    // A reminder-only line that no family claims has no rules meaning.
                }
                CanonicalParseOutcome::Unsupported => {
                    let iterations = unsupported_iteration(&input, ability_index, ability_kind);
                    abilities.push(ParsedOracleAbility {
                        source,
                        ability_type: ability_kind.to_string(),
                        status: "unsupported".to_string(),
                        recognizer: RecognizerProvenance::Unclaimed,
                        rule: None,
                        entities,
                        iterations,
                        diagnostics: vec![ParserDiagnostic {
                            code: "unsupported_oracle_ability".to_string(),
                            message: "No token-driven native automaton claimed this ability."
                                .to_string(),
                            severity: "unsupported".to_string(),
                            automaton: None,
                            state: None,
                            token_index: None,
                            span_start: None,
                            span_end: None,
                            expected: None,
                            found: None,
                            trace: Vec::new(),
                            owner: None,
                        }],
                    });
                }
                CanonicalParseOutcome::Failed { .. }
                | CanonicalParseOutcome::FailedWithCandidateEvidence { .. }
                    if is_reminder_only_line(&source.text) =>
                {
                    // CR 207.2: an unclaimed reminder-only line is not an ability.
                }
                CanonicalParseOutcome::Failed {
                    failure,
                    recognizer,
                }
                | CanonicalParseOutcome::FailedWithCandidateEvidence {
                    failure,
                    recognizer,
                    ..
                } => {
                    let failure_kind = { native_failure_kind(&input, promoted_ability_kind) };
                    let iterations = unsupported_iteration(&input, ability_index, failure_kind);
                    abilities.push(ParsedOracleAbility {
                        source,
                        ability_type: failure_kind.to_string(),
                        status: "unsupported".to_string(),
                        recognizer,
                        rule: None,
                        entities,
                        iterations,
                        diagnostics: std::iter::once(("oracle_machine_failure", failure))
                            .chain(
                                candidate_failure.into_iter().map(|candidate| {
                                    ("oracle_candidate_machine_failure", candidate)
                                }),
                            )
                            .map(|(code, failure)| {
                                let trace_start = failure.trace.len().saturating_sub(32);
                                ParserDiagnostic {
                                    code: code.to_string(),
                                    message: failure.to_string(),
                                    severity: "unsupported".to_string(),
                                    automaton: Some(failure.automaton.to_string()),
                                    state: Some(failure.state.to_string()),
                                    token_index: Some(failure.token_index),
                                    span_start: Some(failure.span_start),
                                    span_end: Some(failure.span_end),
                                    expected: Some(failure.expected),
                                    found: failure.actual,
                                    trace: failure.trace[trace_start..]
                                        .iter()
                                        .map(|transition| ParserTransitionDiagnostic {
                                            state: transition.state.to_string(),
                                            token_index: transition.token_index,
                                        })
                                        .collect(),
                                    owner: failure.owner.map(ToOwned::to_owned),
                                }
                            })
                            .collect(),
                    });
                }
            }
            if let Some(level) = announced_class_level {
                minimum_class_level = level;
            }
        }
    }
    compose_card_rules_for_request(&request, &mut abilities);
    // Binding validity is checked after composition in the owning face context.
    validate_native_contextual_bindings(&request, &mut abilities);
    reject_parts_without_layout_runtime(&card_structure, &mut abilities);
    let status = if abilities
        .iter()
        .all(|ability| ability.status == "canonical")
    {
        "canonical"
    } else {
        "unsupported"
    }
    .to_string();
    let diagnostics = abilities
        .iter()
        .flat_map(|ability| ability.diagnostics.clone())
        .collect();
    let stages = build_stages(&abilities);

    OracleCardParseResult {
        schema_version: PARSER_SCHEMA_VERSION.to_string(),
        status,
        card_structure: Some(card_structure),
        context,
        abilities,
        stages,
        diagnostics,
    }
}

#[cfg(test)]
#[path = "candidate_failure_evidence_tests.rs"]
mod candidate_failure_evidence_tests;
