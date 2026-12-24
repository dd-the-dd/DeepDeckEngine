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
/// spell paragraphs before it (CR 207.2c: its label has no rules meaning;
/// CR 608.2c: one spell's instructions in written order, in one lexical
/// scope). The nearest run of consecutive canonical spell paragraphs of the
/// same face is tried from the paragraph just before it backwards, so an
/// antecedent two paragraphs up (`Target creature gets -4/-0 ... / Draw a
/// card. / Addendum — ..., tap that creature`) is found while a shorter
/// continuation keeps priority. Returns the index of the first paragraph
/// the continuation replaces with it; `None` unless one joined text is one
/// canonical spell ability.
#[allow(clippy::too_many_arguments)]
fn continue_spell_paragraph_run(
    face_name: &str,
    face_type_line: &str,
    abilities: &[ParsedOracleAbility],
    paragraph: &AbilitySource,
    body_offset: usize,
    name_context: &NameResolutionContext,
    named_cards: &CatalogNamedCardIndex,
    named_tokens: &CatalogNamedTokenIndex,
    card_structure: &CardStructurePlan,
) -> Option<(usize, ParsedOracleAbility)> {
    let run = abilities
        .iter()
        .rev()
        .take_while(|previous| {
            previous.status == "canonical"
                && previous.ability_type == "spellAbility"
                && previous.source.face_id == paragraph.face_id
        })
        .count();
    (1..=run).find_map(|length| {
        let first = abilities.len() - length;
        compile_continued_spell_paragraph(
            face_name,
            face_type_line,
            &abilities[first..],
            paragraph,
            body_offset,
            first,
            name_context,
            named_cards,
            named_tokens,
            card_structure,
        )
        .map(|continued| (first, continued))
    })
}

/// The labeled spell paragraph `paragraph` read as the continuation of the
/// consecutive spell paragraphs `previous` (CR 207.2c, 608.2c). `None`
/// unless the joined text is one canonical spell ability.
#[allow(clippy::too_many_arguments)]
fn compile_continued_spell_paragraph(
    face_name: &str,
    face_type_line: &str,
    previous: &[ParsedOracleAbility],
    paragraph: &AbilitySource,
    body_offset: usize,
    ability_index: usize,
    name_context: &NameResolutionContext,
    named_cards: &CatalogNamedCardIndex,
    named_tokens: &CatalogNamedTokenIndex,
    card_structure: &CardStructurePlan,
) -> Option<ParsedOracleAbility> {
    let first = previous.first()?;
    let body = paragraph.text.get(body_offset..)?.trim_start();
    let previous_text = previous
        .iter()
        .map(|ability| ability.source.text.trim_end())
        .collect::<Vec<_>>()
        .join(" ");
    let source = AbilitySource {
        face_id: first.source.face_id.clone(),
        text: format!("{previous_text} {body}"),
        line_start: first.source.line_start,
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
        // CR 702.148a: a face with Cleave compiles each bracketed paragraph
        // in both readings (`canonical/cleave_paragraph.rs`).
        let face_has_cleave = sources
            .iter()
            .any(|source| super::canonical::is_cleave_keyword_line(&source.text));
        // Band introducers are typed containers of the boundary pass: a body
        // is compiled by the ordinary parser and always carries its gate.
        let band_slots = super::band_gate::plan_band_slots(document.face_type_line, &sources);
        // A bounding `X can't be ...` paragraph printed before the spell
        // paragraph whose X it bounds, with its own text.
        let mut pending_x_constraint: Option<(
            super::canonical::XValueConstraintSentence,
            AbilitySource,
        )> = None;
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
            // CR 107.3, 601.2b, 602.2b: the sentences that declare X (`X
            // can't be BOUND.`, `X is NUMERIC.`, a mana type every mode
            // repeats) belong to the ability announcing X. The ability is
            // parsed without them and they are written onto its own
            // declaration; a paragraph of only such sentences amends the
            // ability announcing X.
            // The paragraph is tokenized once; only a constraint that
            // shortens the ability re-tokenizes the remaining body.
            // The counter names a definition reads (`X is the number of pin
            // counters on this artifact`) need the same contextual lexical
            // pass as the ability body.
            let mut paragraph_entities = recognize_oracle_entities(&source.text);
            resolve_counter_name_spans(&mut paragraph_entities);
            let x_constraint = super::canonical::final_x_value_constraint(&paragraph_entities);
            let mut paragraph_entities = Some(paragraph_entities);
            let face_mana_cost_has_x = match source.face_id.as_deref() {
                Some(face_id) => request
                    .faces
                    .iter()
                    .find(|face| face.id == face_id)
                    .and_then(|face| face.mana_cost.as_deref()),
                None => request.mana_cost.as_deref(),
            }
            .is_some_and(|mana_cost| mana_cost.contains("{X}"));
            let mut original_source = None;
            let source = match &x_constraint {
                None => source,
                Some(sentence) => {
                    let unsupported =
                        |source: AbilitySource, diagnostic: ParserDiagnostic| ParsedOracleAbility {
                            entities: recognize_oracle_entities(&source.text),
                            source,
                            ability_type: "unclassifiedAbility".to_string(),
                            status: "unsupported".to_string(),
                            recognizer: RecognizerProvenance::Unclaimed,
                            rule: None,
                            iterations: Vec::new(),
                            diagnostics: vec![diagnostic],
                        };
                    if let Some(diagnostic) = sentence.reading_failure() {
                        let diagnostic = diagnostic.clone();
                        abilities.push(unsupported(source, diagnostic));
                        continue;
                    }
                    if sentence.covers_paragraph(&source.text) {
                        let same_face = |ability: &ParsedOracleAbility| {
                            ability.source.face_id == source.face_id
                        };
                        // An instant or sorcery face announces X while its
                        // spell is cast (CR 601.2b): the paragraph bounds
                        // that spell's X, printed before or after it. On any
                        // other face it bounds the ability printed before it.
                        let spell_face = document.face_type_line.split_whitespace().any(|word| {
                            word.eq_ignore_ascii_case("instant")
                                || word.eq_ignore_ascii_case("sorcery")
                        });
                        let previous_spell = abilities.iter().rposition(|ability| {
                            same_face(ability) && ability.ability_type == "spellAbility"
                        });
                        if spell_face && previous_spell.is_none() {
                            if pending_x_constraint.is_some() {
                                abilities.push(unsupported(
                                    source.clone(),
                                    super::canonical::x_value_constraint_without_announcer(
                                        source.text.len(),
                                    ),
                                ));
                                continue;
                            }
                            pending_x_constraint = Some((sentence.clone(), source));
                            continue;
                        }
                        let announcer = previous_spell.or_else(|| {
                            (!spell_face)
                                .then(|| abilities.len().checked_sub(1))
                                .flatten()
                                .filter(|&last| same_face(&abilities[last]))
                        });
                        let text_len = source.text.len();
                        let applied = match announcer {
                            Some(index) if abilities[index].status == "canonical" => abilities
                                [index]
                                .rule
                                .as_mut()
                                .map_or(Ok(()), |rule| {
                                    super::canonical::apply_x_value_constraint_sentence(
                                        rule,
                                        sentence,
                                        face_mana_cost_has_x,
                                        text_len,
                                    )
                                })
                                .map(|()| index),
                            // An announcer that failed keeps its own failure;
                            // the bound is not applied to an unread ability.
                            Some(index) => Ok(index),
                            None => Err(super::canonical::x_value_constraint_without_announcer(
                                text_len,
                            )),
                        };
                        match applied {
                            Ok(index) => {
                                let announcer = &mut abilities[index];
                                announcer.source.text = format!(
                                    "{} {}",
                                    announcer.source.text.trim_end(),
                                    source.text.trim()
                                );
                                announcer.source.line_end =
                                    announcer.source.line_end.max(source.line_end);
                            }
                            Err(diagnostic) => abilities.push(unsupported(source, diagnostic)),
                        }
                        continue;
                    }
                    let body = AbilitySource {
                        text: sentence.remaining_text(&source.text),
                        ..source.clone()
                    };
                    original_source = Some(source);
                    body
                }
            };
            let ability_index = abilities.len();
            let mut bounding_paragraph: Option<AbilitySource> = None;
            #[cfg(feature = "automata-trace")]
            let _trace_ability = super::automata_trace::scope_ability(ability_index);
            let raw_entities = match (original_source.is_none(), paragraph_entities.take()) {
                (true, Some(entities)) => entities,
                _ => recognize_oracle_entities(&source.text),
            };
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
            let parse_outcome =
                with_source_face_type_line(
                    document.face_type_line,
                    || match announced_class_level {
                        Some(level) => compile_class_level_up_line(&input, level),
                        None => {
                            match super::canonical::cleave_readings(face_has_cleave, &source.text) {
                                Some(readings) => super::canonical::compile_cleave_paragraph(
                                    readings,
                                    &mut compile_expanded,
                                ),
                                None => expand_keyword_template_line(&input, &mut compile_expanded)
                                    .unwrap_or_else(|| {
                                        parse_canonical_rule_native(&input, promoted_ability_kind)
                                    }),
                            }
                        }
                    },
                );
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
                && let Some((first, continued)) = continue_spell_paragraph_run(
                    document.face_name,
                    document.face_type_line,
                    &abilities,
                    &source,
                    body_offset,
                    &name_context,
                    &named_cards,
                    &named_tokens,
                    &card_structure,
                )
            {
                abilities.truncate(first);
                abilities.push(continued);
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
                    if let Some(sentence) = &x_constraint
                        && let Err(diagnostic) = super::canonical::apply_x_value_constraint_sentence(
                            &mut draft.rule,
                            sentence,
                            face_mana_cost_has_x,
                            source.text.len(),
                        )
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
                    if semantic_kind(&draft.rule) == Some("spellAbility")
                        && let Some((sentence, paragraph)) = pending_x_constraint.take()
                    {
                        let applied = super::canonical::apply_x_value_constraint_sentence(
                            &mut draft.rule,
                            &sentence,
                            face_mana_cost_has_x,
                            paragraph.text.len(),
                        );
                        bounding_paragraph = Some(paragraph);
                        if let Err(diagnostic) = applied {
                            abilities.push(ParsedOracleAbility {
                                source,
                                ability_type: "spellAbility".to_string(),
                                status: "unsupported".to_string(),
                                recognizer,
                                rule: None,
                                entities,
                                iterations: Vec::new(),
                                diagnostics: vec![diagnostic],
                            });
                            continue;
                        }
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
            // The ability keeps its whole text; its tokens and spans are
            // those of the prefix the parser read.
            if let Some(original) = original_source
                && let Some(ability) = abilities.get_mut(ability_index)
            {
                ability.source = original;
            }
            // A bounding paragraph printed before its spell joins the spell's
            // text after it, so the spell's own token spans stay valid.
            if let Some(paragraph) = bounding_paragraph
                && let Some(ability) = abilities.get_mut(ability_index)
            {
                ability.source.text = format!(
                    "{} {}",
                    ability.source.text.trim_end(),
                    paragraph.text.trim()
                );
                ability.source.line_start = ability.source.line_start.min(paragraph.line_start);
            }
            if let Some(level) = announced_class_level {
                minimum_class_level = level;
            }
        }
        // A bounding paragraph whose spell never followed bounds nothing.
        if let Some((_, paragraph)) = pending_x_constraint {
            let diagnostic =
                super::canonical::x_value_constraint_without_announcer(paragraph.text.len());
            abilities.push(ParsedOracleAbility {
                entities: recognize_oracle_entities(&paragraph.text),
                source: paragraph,
                ability_type: "unclassifiedAbility".to_string(),
                status: "unsupported".to_string(),
                recognizer: RecognizerProvenance::Unclaimed,
                rule: None,
                iterations: Vec::new(),
                diagnostics: vec![diagnostic],
            });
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

thread_local! {
    /// The type line of the face whose ability is being parsed. A grant whose
    /// subject is the ability source compiles its quoted abilities with it.
    static SOURCE_FACE_TYPE_LINE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

fn with_source_face_type_line<T>(type_line: &str, read: impl FnOnce() -> T) -> T {
    let enclosing = SOURCE_FACE_TYPE_LINE.with(|slot| slot.replace(Some(type_line.to_string())));
    let result = read();
    SOURCE_FACE_TYPE_LINE.with(|slot| *slot.borrow_mut() = enclosing);
    result
}

/// The type line of the face whose ability is being parsed, if any.
pub(in crate::oracle) fn source_face_type_line() -> Option<String> {
    SOURCE_FACE_TYPE_LINE.with(|slot| slot.borrow().clone())
}
