//! Compiles a template keyword (CR 702) through the ordinary ability parser.
//!
//! The keyword line is read by `automata/keyword_template.rs`, which returns
//! the keyword's rules definition instantiated with the printed parameter.
//! Each instantiated ability is then compiled by the caller's ordinary
//! per-ability pipeline in the same face context, so the keyword inherits every
//! grammar and runtime capability of printed text. The result is one
//! `keywordExpansion` rule carrying the keyword's provenance and the compiled
//! rules; `keyword_expansion_rules` flattens it into the playable rules.
//!
//! A part that the ordinary parser does not compile fails the whole keyword
//! explicitly (`keyword.template.expansion`), with the part's own failure kept
//! as candidate evidence. Nothing is approximated or silently dropped.
use super::super::*;
use crate::oracle::model::RecognizerProvenance;
use crate::oracle::syntax::AbilityInput;

/// The IR kind of a compiled template keyword, before flattening.
pub(in crate::oracle::canonical) const KEYWORD_EXPANSION_KIND: &str = "keywordExpansion";
/// The field naming the keyword and its parameters on every flattened rule.
pub(in crate::oracle::canonical) const KEYWORD_PROVENANCE_FIELD: &str = "keywordProvenance";

/// Fields owned by the expansion itself. Every other top-level field of the
/// expansion (placement such as `minimumClassLevel` or `roomDoorIndex`, added
/// by the pipeline after parsing) applies to each expanded rule.
const EXPANSION_FIELDS: &[&str] = &[
    "kind",
    "source",
    "keyword",
    "parameters",
    "definition",
    "namedAction",
    "rules",
];

fn parameters(invocation: &KeywordTemplateInvocation) -> Value {
    let mut parameters = serde_json::Map::new();
    if let Some(count) = invocation.arguments.count {
        parameters.insert("N".to_string(), Value::from(count));
    }
    if let Some(definition) = &invocation.variable_count {
        parameters.insert("N".to_string(), Value::from("X"));
        parameters.insert("whereX".to_string(), Value::from(definition.as_str()));
    }
    if let Some(cost) = &invocation.arguments.cost {
        parameters.insert("cost".to_string(), Value::from(cost.as_str()));
    }
    if let Some(threshold) = invocation.arguments.threshold {
        parameters.insert("threshold".to_string(), Value::from(threshold));
    }
    Value::Object(parameters)
}

fn definition(invocation: &KeywordTemplateInvocation) -> Value {
    let document = keyword_template_document();
    json!({
        "rulesSection": invocation.rules_section(),
        "rulesClause": invocation.template.rules_clause,
        "templateVersion": invocation.template.template_version,
        "catalogVersion": document.catalog_version,
        "rulesEffectiveDate": document.rules_effective_date,
    })
}

fn expansion_failure(
    input: &AbilityInput<'_>,
    invocation: &KeywordTemplateInvocation,
    part: usize,
    reason: String,
) -> MachineFailure {
    let mut cursor = OracleTokenCursor::new("keyword-template", input.tokens);
    cursor.enter("keyword.template.expansion");
    let (span_start, span_end) = match (input.tokens.first(), input.tokens.last()) {
        (Some(first), Some(last)) => (first.span_start, last.span_end),
        _ => (0, 0),
    };
    cursor.fail_with_span(
        &format!(
            "the {} definition (CR {}) compiled by the shared ability parser; part {} \"{}\" {}",
            invocation.template.canonical_id,
            invocation.template.rules_section,
            part + 1,
            invocation.abilities[part],
            reason
        ),
        0,
        span_start,
        span_end,
        invocation.abilities[part].clone(),
    )
}

fn intrinsic_failure(
    input: &AbilityInput<'_>,
    state: &'static str,
    expected: &str,
) -> MachineFailure {
    let mut cursor = OracleTokenCursor::new("keyword-template", input.tokens);
    cursor.enter(state);
    let (span_start, span_end) = match (input.tokens.first(), input.tokens.last()) {
        (Some(first), Some(last)) => (first.span_start, last.span_end),
        _ => (0, 0),
    };
    let found = input
        .tokens
        .first()
        .map(|token| token.raw.clone())
        .unwrap_or_default();
    cursor.fail_with_span(expected, 0, span_start, span_end, found)
}

/// The typed rule of an intrinsic keyword definition (CR 702.1). A keyword
/// ability intrinsic is the runtime keyword itself (its state check or
/// entry choice belongs to the engine rule that reads the keyword); an
/// activated intrinsic reads its quoted costs with the shared activation-cost
/// sequence and composes them with an ordinary zone-change effect.
fn lower_intrinsic_definition(
    input: &AbilityInput<'_>,
    invocation: &KeywordTemplateInvocation,
    intrinsic: KeywordIntrinsic,
) -> Result<Value, MachineFailure> {
    // CR 702.131a: ascend on an instant or sorcery is a spell ability, one
    // instruction of the spell's program; CR 702.131b: on a permanent it is
    // the static state check the runtime keyword performs.
    if intrinsic == KeywordIntrinsic::Ascend && spell_face(input.face_type_line) {
        return Ok(json!({
            "kind": "spellAbility",
            "source": self_ref(),
            "effects": [{ "kind": "ascend", "player": controller() }],
        }));
    }
    if intrinsic == KeywordIntrinsic::Ascend
        && !crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type(
            input.face_type_line,
        )
    {
        return Err(intrinsic_failure(
            input,
            "keyword.template.intrinsic.face",
            "a permanent, instant or sorcery face for ascend (CR 702.131a-b)",
        ));
    }
    if let Some(kind) = intrinsic.keyword_kind() {
        return Ok(json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": { "kind": kind },
        }));
    }
    match intrinsic {
        KeywordIntrinsic::Ninjutsu | KeywordIntrinsic::CommanderNinjutsu => {
            lower_ninjutsu(input, invocation, intrinsic)
        }
        KeywordIntrinsic::Enlist => Ok(lower_enlist()),
        KeywordIntrinsic::Tribute => {
            let count = invocation.arguments.count.ok_or_else(|| {
                intrinsic_failure(
                    input,
                    "keyword.template.intrinsic.count",
                    "the printed number of +1/+1 counters",
                )
            })?;
            Ok(json!({
                "kind": "keywordAbility",
                "source": self_ref(),
                "ability": { "kind": "tribute", "count": count },
            }))
        }
        KeywordIntrinsic::Ascend
        | KeywordIntrinsic::Storied
        | KeywordIntrinsic::ReadAhead
        | KeywordIntrinsic::StartYourEngines
        | KeywordIntrinsic::Phasing
        | KeywordIntrinsic::Compleated
        | KeywordIntrinsic::Daybound
        | KeywordIntrinsic::Nightbound => Err(intrinsic_failure(
            input,
            "keyword.template.intrinsic",
            "a keyword-ability intrinsic with a runtime keyword kind",
        )),
    }
}

/// CR 702.154a: the attack-declaration option, an optional cost to attack
/// (CR 508.1g), and its linked triggered ability. The tapped creature is the
/// event object of that ability, whose power X reads as it resolves.
fn lower_enlist() -> Value {
    json!({
        "kind": "staticAbility",
        "source": self_ref(),
        "activeWhile": active_while_battlefield(),
        "modifiers": [{
            "kind": "enlistAsAttacks",
            "object": self_ref(),
            "reflexive": {
                "kind": "triggeredAbility",
                "source": self_ref(),
                "event": { "kind": "reflexiveTriggerCreated", "object": self_ref() },
                "effects": [
                    {
                        "kind": "bind",
                        "id": "whereX",
                        "value": {
                            "kind": "powerOf",
                            "object": { "kind": "triggeringPermanent" },
                        },
                    },
                    {
                        "kind": "modifyPowerToughness",
                        "object": self_ref(),
                        "power": { "kind": "boundValue", "id": "whereX" },
                        "toughness": { "kind": "integer", "value": 0 },
                        "duration": { "kind": "untilEndOfCurrentTurn" },
                    },
                ],
            },
        }],
    })
}

/// CR 702.49a: `[Cost], Reveal this card from your hand, Return an
/// unblocked attacking creature you control to its owner's hand: Put this
/// card onto the battlefield from your hand tapped and attacking.` The costs
/// are the row's quoted CR costs read by the shared activation-cost sequence;
/// the effect moves the ability's source from hand onto the battlefield
/// tapped, attacking what the returned creature was attacking (CR 702.49c).
fn lower_ninjutsu(
    input: &AbilityInput<'_>,
    invocation: &KeywordTemplateInvocation,
    intrinsic: KeywordIntrinsic,
) -> Result<Value, MachineFailure> {
    let text = invocation.activation_costs.as_deref().ok_or_else(|| {
        intrinsic_failure(
            input,
            "keyword.template.intrinsic.costs",
            "the intrinsic definition's quoted activation costs",
        )
    })?;
    let mut tokens = crate::oracle::syntax::recognize_entities(text);
    if intrinsic == KeywordIntrinsic::CommanderNinjutsu
        && !remove_command_zone_alternative(&mut tokens)
    {
        return Err(intrinsic_failure(
            input,
            "keyword.template.intrinsic.command-zone",
            "the definition's `or from the command zone` (CR 702.49d)",
        ));
    }
    let mut cursor = OracleTokenCursor::new("keyword-template-intrinsic", &tokens);
    cursor.enter("keyword.template.intrinsic.costs");
    let costs = recognize_activation_cost_sequence(&mut cursor)?;
    cursor.enter("keyword.template.intrinsic.costs-complete");
    cursor.finish()?;
    let lowered = lower_activation_cost_list(&mut cursor, &costs.costs)?;
    cursor.enter("keyword.template.intrinsic.returned-attacker");
    let returned = lowered
        .iter()
        .filter(|cost| cost["kind"] == "returnPermanentToOwnersHand")
        .filter_map(|cost| {
            (cost["permanent"]["kind"] == "chosenObject")
                .then(|| cost["permanent"]["id"].as_str())
                .flatten()
        })
        .collect::<Vec<_>>();
    let [returned] = returned.as_slice() else {
        return Err(cursor.fail("exactly one chosen attacker returned to its owner's hand"));
    };
    let returned = (*returned).to_string();
    let decisions = lower_activation_cost_decisions(&costs);
    let mut rule = json!({
        "kind": "activatedAbility",
        "source": self_ref(),
        "costs": lowered,
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": decisions,
        },
        "effects": [{
            "kind": "moveAbilitySourceToBattlefield",
            "from": "hand",
            "tapped": true,
            "attacking": {
                "kind": "sameDefenderAs",
                "object": { "kind": "chosenObject", "id": returned },
            },
        }],
    });
    // CR 702.49a: the ability functions only while the card is in a hand.
    rule["activationZone"] = json!("hand");
    // CR 509.1h: no attacker is unblocked before blockers are declared, so
    // the ability is activatable only from the declare-blockers step on.
    rule["activationCondition"] = json!({ "kind": "ninjutsuTiming" });
    Ok(rule)
}

/// Takes the second zone of `from your hand or from the command zone` out of
/// the quoted costs: the ability lowered from the rest functions in the hand,
/// and `command_zone_activation` is the same ability in the other zone.
fn remove_command_zone_alternative(
    tokens: &mut Vec<crate::oracle::model::RecognizedEntity>,
) -> bool {
    const ALTERNATIVE: [&str; 5] = ["or", "from", "the", "command", "zone"];
    let start = tokens.windows(ALTERNATIVE.len()).position(|window| {
        window
            .iter()
            .zip(ALTERNATIVE)
            .all(|(token, word)| token.raw.eq_ignore_ascii_case(word))
    });
    let Some(start) = start else {
        return false;
    };
    tokens.drain(start..start + ALTERNATIVE.len());
    true
}

/// The command-zone half of commander ninjutsu (CR 702.49d): the ability of
/// the hand, activated from and moving its source from the command zone.
fn command_zone_activation(hand_rule: &Value) -> Value {
    let mut rule = hand_rule.clone();
    rule["activationZone"] = json!("command");
    rule["effects"][0]["from"] = json!("command");
    rule
}

/// CR 720.3a: `To solve — [Condition]` means "At the beginning of your end
/// step, if [condition] and this Case is not solved, this Case becomes
/// solved." The definition quotes the rule with its one parameter.
const TO_SOLVE_DEFINITION: &str = "At the beginning of your end step, if $condition and this Case is not solved, this Case becomes solved.";
/// The reminder a Case prints after its `To solve` condition.
const TO_SOLVE_REMINDER: &str = "If unsolved, solve at the beginning of your end step.";

/// The `To solve` keyword of a Case (CR 720.3a). The printed condition is
/// one sentence; it instantiates the CR definition, which the ordinary
/// ability parser compiles in this face's context, so the condition is read
/// by the shared intervening-if condition grammar (CR 603.4) and the solved
/// designation by the shared designation registry (CR 720.3b). An optional
/// reminder must be the printed reminder. `None` when the line is not a
/// `To solve` line of a Case face.
fn expand_case_to_solve_line(
    input: &AbilityInput<'_>,
    compile: &mut dyn FnMut(&str) -> CanonicalParseOutcome,
) -> Option<CanonicalParseOutcome> {
    let start = case_to_solve_condition_start(input.tokens, input.face_type_line)?;
    let failed = |failure: MachineFailure| CanonicalParseOutcome::Failed {
        failure,
        recognizer: RecognizerProvenance::Native,
    };
    let mut cursor = OracleTokenCursor::new("keyword-to-solve", input.tokens);
    cursor.enter("keyword.to-solve.label");
    if let Err(failure) = cursor.advance_to(start) {
        return Some(failed(failure));
    }
    let condition = match read_to_solve_condition(&mut cursor, &input.source.text) {
        Ok(condition) => condition,
        Err(failure) => return Some(failed(failure)),
    };
    let reminder = cursor.peek() == Some("(");
    if reminder && let Err(failure) = read_to_solve_reminder(&mut cursor) {
        return Some(failed(failure));
    }
    cursor.enter("keyword.to-solve.complete");
    if let Err(failure) = cursor.finish() {
        return Some(failed(failure));
    }
    let ability = TO_SOLVE_DEFINITION.replace("$condition", &condition);
    let rule = match compile(&ability) {
        CanonicalParseOutcome::Parsed { draft, .. } => draft.rule,
        CanonicalParseOutcome::Failed { failure, .. }
        | CanonicalParseOutcome::FailedWithCandidateEvidence { failure, .. } => {
            cursor.enter("keyword.to-solve.expansion");
            let expansion = cursor.fail(&format!(
                "the To solve definition (CR 720.3a) compiled by the shared ability parser; \"{ability}\" stopped in {}",
                failure.state
            ));
            return Some(CanonicalParseOutcome::FailedWithCandidateEvidence {
                failure: expansion,
                candidate_failure: failure,
                recognizer: RecognizerProvenance::Native,
            });
        }
        CanonicalParseOutcome::Unsupported => {
            cursor.enter("keyword.to-solve.expansion");
            return Some(failed(cursor.fail(
                "the To solve definition (CR 720.3a) claimed by an ability reader",
            )));
        }
    };
    let document = keyword_template_document();
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Some(CanonicalParseOutcome::Parsed {
        draft: draft(
            json!({
                "kind": KEYWORD_EXPANSION_KIND,
                "source": self_ref(),
                "keyword": "to-solve",
                "parameters": { "condition": condition },
                "definition": {
                    "rulesSection": "720.3a",
                    "rulesClause": "case.cr-720-3a",
                    "templateVersion": 1,
                    "catalogVersion": document.catalog_version,
                    "rulesEffectiveDate": document.rules_effective_date,
                },
                "rules": [rule],
            }),
            &[
                "Recognize the To solve keyword of a Case face (CR 720.3)",
                "Read its one-sentence condition",
                if reminder {
                    "Validate the printed reminder"
                } else {
                    "No printed reminder"
                },
                "Instantiate the CR 720.3a definition with the printed condition",
                "Compile it with the ordinary ability parser",
                &trace,
            ],
        ),
        recognizer: RecognizerProvenance::Native,
    })
}

/// The condition sentence: every token up to its period, which must be the
/// last token before the reminder or the end of the line. Returned as
/// printed, without the period.
fn read_to_solve_condition(
    cursor: &mut OracleTokenCursor<'_>,
    text: &str,
) -> MachineResult<String> {
    cursor.enter("keyword.to-solve.condition");
    let remaining = cursor.token_slice(cursor.position(), usize::MAX);
    let length = remaining
        .iter()
        .position(|token| token.raw == "(")
        .unwrap_or(remaining.len());
    let sentence = &remaining[..length];
    let period = sentence.iter().position(|token| token.raw == ".");
    cursor.require(
        period.is_some_and(|period| period > 0 && period + 1 == sentence.len()),
        "one condition sentence ended by its period",
    )?;
    let (Some(first), Some(last)) = (sentence.first(), sentence.get(length.saturating_sub(2)))
    else {
        return Err(cursor.fail("a To solve condition"));
    };
    let condition = text
        .get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a To solve condition inside the ability text"))?;
    cursor.advance_to(cursor.position() + length)?;
    Ok(condition)
}

/// `(If unsolved, solve at the beginning of your end step.)`, token by token.
fn read_to_solve_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.to-solve.reminder");
    cursor.consume("(")?;
    let expected = crate::oracle::syntax::recognize_entities(TO_SOLVE_REMINDER);
    for word in &expected {
        cursor.require(
            cursor
                .peek()
                .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(&word.raw)),
            "the To solve reminder (CR 720.3a)",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("keyword.to-solve.reminder.close");
    cursor.consume(")")?;
    Ok(())
}

/// CR 702.72a: "Champion an [object]" means "When this permanent enters,
/// sacrifice it unless you exile another [object] you control" and "When this
/// permanent leaves the battlefield, return the exiled card to the battlefield
/// under its owner's control." The two abilities are linked (CR 702.72b,
/// 607.2a): card composition links the exile of the `unless` payment to the
/// reader of the exiled card.
const CHAMPION_DEFINITIONS: [&str; 2] = [
    "When this permanent enters, sacrifice it unless you exile another $object you control.",
    "When this permanent leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
];
/// The reminder a champion card prints; `this` may be followed by the
/// face's own noun (`When this creature enters`).
const CHAMPION_REMINDER: &str = "When this enters, sacrifice it unless you exile another $object you control. When this leaves the battlefield, that card returns to the battlefield.";

/// `Champion a|an OBJECT [(reminder)]` (CR 702.72a). The object is printed
/// text the shared payment grammar reads inside the instantiated definition,
/// so any object query the `unless` exile payment supports composes. `None`
/// when the line does not start with `Champion a|an`.
fn expand_champion_line(
    input: &AbilityInput<'_>,
    compile: &mut dyn FnMut(&str) -> CanonicalParseOutcome,
) -> Option<CanonicalParseOutcome> {
    let word = |index: usize, expected: &str| {
        input
            .tokens
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    if !(word(0, "champion") && (word(1, "a") || word(1, "an"))) {
        return None;
    }
    let failed = |failure: MachineFailure| CanonicalParseOutcome::Failed {
        failure,
        recognizer: RecognizerProvenance::Native,
    };
    let mut cursor = OracleTokenCursor::new("keyword-champion", input.tokens);
    cursor.enter("keyword.champion.lexeme");
    if let Err(failure) = cursor.advance_to(2) {
        return Some(failed(failure));
    }
    let object = match read_champion_object(&mut cursor, &input.source.text) {
        Ok(object) => object,
        Err(failure) => return Some(failed(failure)),
    };
    let reminder = cursor.peek() == Some("(");
    if reminder && let Err(failure) = read_champion_reminder(&mut cursor, &object) {
        return Some(failed(failure));
    }
    cursor.enter("keyword.champion.complete");
    if let Err(failure) = cursor.finish() {
        return Some(failed(failure));
    }
    let mut rules = Vec::with_capacity(CHAMPION_DEFINITIONS.len());
    for definition in CHAMPION_DEFINITIONS {
        let ability = definition.replace("$object", &object);
        match compile(&ability) {
            CanonicalParseOutcome::Parsed { draft, .. } => rules.push(draft.rule),
            CanonicalParseOutcome::Failed { failure, .. }
            | CanonicalParseOutcome::FailedWithCandidateEvidence { failure, .. } => {
                cursor.enter("keyword.champion.expansion");
                let expansion = cursor.fail(&format!(
                    "the champion definition (CR 702.72a) compiled by the shared ability parser; \"{ability}\" stopped in {}",
                    failure.state
                ));
                return Some(CanonicalParseOutcome::FailedWithCandidateEvidence {
                    failure: expansion,
                    candidate_failure: failure,
                    recognizer: RecognizerProvenance::Native,
                });
            }
            CanonicalParseOutcome::Unsupported => {
                cursor.enter("keyword.champion.expansion");
                return Some(failed(cursor.fail(
                    "the champion definition (CR 702.72a) claimed by an ability reader",
                )));
            }
        }
    }
    let document = keyword_template_document();
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Some(CanonicalParseOutcome::Parsed {
        draft: draft(
            json!({
                "kind": KEYWORD_EXPANSION_KIND,
                "source": self_ref(),
                "keyword": "champion",
                "parameters": { "object": object },
                "definition": {
                    "rulesSection": "702.72a",
                    "rulesClause": "champion.cr-702-72a",
                    "templateVersion": 1,
                    "catalogVersion": document.catalog_version,
                    "rulesEffectiveDate": document.rules_effective_date,
                },
                "rules": rules,
            }),
            &[
                "Recognize the champion keyword and its article (CR 702.72a)",
                "Read the printed object up to the reminder or the end of the line",
                if reminder {
                    "Validate the printed reminder against the object"
                } else {
                    "No printed reminder"
                },
                "Instantiate both linked CR 702.72a definitions with the printed object",
                "Compile each with the ordinary ability parser",
                &trace,
            ],
        ),
        recognizer: RecognizerProvenance::Native,
    })
}

/// The printed object: every token up to the reminder or the end of the
/// line, without a sentence boundary. Returned as printed.
fn read_champion_object(cursor: &mut OracleTokenCursor<'_>, text: &str) -> MachineResult<String> {
    cursor.enter("keyword.champion.object");
    let remaining = cursor.token_slice(cursor.position(), usize::MAX);
    let length = remaining
        .iter()
        .position(|token| token.raw == "(")
        .unwrap_or(remaining.len());
    let object = &remaining[..length];
    cursor.require(
        !object.is_empty()
            && !object
                .iter()
                .any(|token| matches!(token.raw.as_str(), "." | "," | ";" | ":")),
        "one object phrase after `Champion a|an`",
    )?;
    let (Some(first), Some(last)) = (object.first(), object.last()) else {
        return Err(cursor.fail("a champion object"));
    };
    let printed = text
        .get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a champion object inside the ability text"))?;
    cursor.advance_to(cursor.position() + length)?;
    Ok(printed)
}

/// The printed champion reminder, token by token, with the object in both
/// places. `this` may be followed by one noun, the same at each occurrence.
fn read_champion_reminder(cursor: &mut OracleTokenCursor<'_>, object: &str) -> MachineResult<()> {
    cursor.enter("keyword.champion.reminder");
    cursor.consume("(")?;
    let expected =
        crate::oracle::syntax::recognize_entities(&CHAMPION_REMINDER.replace("$object", object));
    let same =
        |raw: &str, expected: &str| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected);
    let mut source_noun: Option<String> = None;
    for (index, word) in expected.iter().enumerate() {
        let follows_this = index > 0 && expected[index - 1].raw.eq_ignore_ascii_case("this");
        if follows_this && cursor.peek().is_some_and(|raw| !same(raw, &word.raw)) {
            // `When this creature enters`: one noun naming the source.
            let noun = cursor.peek().unwrap_or_default().to_ascii_lowercase();
            cursor.require(
                source_noun.as_ref().is_none_or(|first| *first == noun),
                "the same source noun after each `this` of the champion reminder",
            )?;
            source_noun = Some(noun);
            cursor.advance_to(cursor.position() + 1)?;
        }
        cursor.require(
            cursor.peek().is_some_and(|raw| same(raw, &word.raw)),
            "the champion reminder (CR 702.72a)",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("keyword.champion.reminder.close");
    cursor.consume(")")?;
    Ok(())
}

/// The items of a keyword line that lists a template keyword (CR 702.1).
pub(crate) fn template_keyword_line_items(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> Option<Vec<(usize, usize)>> {
    super::super::automata::template_keyword_line_items(tokens)
}

/// Expands a template keyword line, or `None` when no template keyword owns
/// it. `compile` runs the ordinary per-ability parser on one ability text in
/// the face context of `input`.
pub(crate) fn expand_keyword_template_line(
    input: &AbilityInput<'_>,
    compile: &mut dyn FnMut(&str) -> CanonicalParseOutcome,
) -> Option<CanonicalParseOutcome> {
    if let Some(outcome) = expand_case_to_solve_line(input, compile) {
        return Some(outcome);
    }
    if let Some(outcome) = expand_champion_line(input, compile) {
        return Some(outcome);
    }
    if let Some(outcome) =
        super::alternative_activation_costs::expand_alternative_activation_costs(input, compile)
    {
        return Some(outcome);
    }
    let invocation = match recognize_keyword_template_line(
        input.tokens,
        &input.source.text,
        input.face_type_line,
    )? {
        Ok(invocation) => invocation,
        Err(failure) => {
            return Some(CanonicalParseOutcome::Failed {
                failure,
                recognizer: RecognizerProvenance::Native,
            });
        }
    };
    let mut rules = Vec::with_capacity(invocation.abilities.len().max(1));
    if let Some(intrinsic) = invocation.template.intrinsic {
        match lower_intrinsic_definition(input, &invocation, intrinsic) {
            Ok(rule) => {
                let command = (intrinsic == KeywordIntrinsic::CommanderNinjutsu)
                    .then(|| command_zone_activation(&rule));
                rules.push(rule);
                rules.extend(command);
            }
            Err(failure) => {
                return Some(CanonicalParseOutcome::Failed {
                    failure,
                    recognizer: RecognizerProvenance::Native,
                });
            }
        }
    }
    for (part, ability) in invocation.abilities.iter().enumerate() {
        let failed = |reason: String, candidate: Option<MachineFailure>| {
            let failure = expansion_failure(input, &invocation, part, reason);
            Some(match candidate {
                Some(candidate_failure) => CanonicalParseOutcome::FailedWithCandidateEvidence {
                    failure,
                    candidate_failure,
                    recognizer: RecognizerProvenance::Native,
                },
                None => CanonicalParseOutcome::Failed {
                    failure,
                    recognizer: RecognizerProvenance::Native,
                },
            })
        };
        // A definition never starts with a keyword line (checked for every
        // row), so this recursion is one level deep.
        match compile(ability) {
            CanonicalParseOutcome::Parsed { draft, .. } => rules.push(draft.rule),
            CanonicalParseOutcome::Failed { failure, .. }
            | CanonicalParseOutcome::FailedWithCandidateEvidence { failure, .. } => {
                let reason = format!("stopped in {}", failure.state);
                return failed(reason, Some(failure));
            }
            CanonicalParseOutcome::Unsupported => {
                return failed("was claimed by no ability reader".to_string(), None);
            }
        }
    }
    if let Some(band) = invocation.template.threshold_band {
        match (band, invocation.arguments.threshold) {
            (KeywordThresholdBand::StationCreature, Some(threshold)) => {
                let Ok(minimum) = u32::try_from(threshold) else {
                    return Some(CanonicalParseOutcome::Failed {
                        failure: intrinsic_failure(
                            input,
                            "keyword.template.threshold-band.value",
                            "a representable band threshold",
                        ),
                        recognizer: RecognizerProvenance::Native,
                    });
                };
                rules.push(crate::oracle::band_gate::station_creature_band_rule(
                    minimum,
                ));
            }
            // No reminder named a power/toughness striation: the face has no
            // creature band (checked against the face by the line reader).
            (KeywordThresholdBand::StationCreature, None) => {}
        }
    }
    let mut rule = json!({
        "kind": KEYWORD_EXPANSION_KIND,
        "source": self_ref(),
        "keyword": invocation.template.canonical_id,
        "parameters": parameters(&invocation),
        "definition": definition(&invocation),
        "rules": rules,
    });
    if let Some(action) = &invocation.template.named_action {
        rule["namedAction"] = json!({
            "lemma": action.lemma,
            "performedBy": action.performed_by.as_str(),
        });
    }
    let expansion = format!(
        "Instantiate the {} definition (CR {}, template v{}) with its printed parameter{}",
        invocation.template.canonical_id,
        invocation.template.rules_section,
        invocation.template.template_version,
        if invocation.template.intrinsic.is_some() {
            " and lower its intrinsic rule to typed primitives"
        } else {
            ""
        }
    );
    let reminder = if invocation.reminder {
        "Validate the printed reminder against the keyword's reminder renderings"
    } else {
        "No printed reminder"
    };
    Some(CanonicalParseOutcome::Parsed {
        draft: draft(
            rule,
            &[
                "Recognize the template keyword lexeme from the shared token stream",
                "Read its parameter with the shared count or mana-cost child",
                reminder,
                &expansion,
                "Compile every instantiated ability with the ordinary ability parser",
                &invocation.trace,
            ],
        ),
        recognizer: RecognizerProvenance::Native,
    })
}

/// The level-up line of a Class (CR 716.2a): `[Cost]: Level N` means
/// "[Cost]: This Class's level becomes N. Activate only if this Class is
/// level N-1 and only as a sorcery." The pipeline calls this only for a line
/// of a Class face that its structural header reader recognized; the costs
/// are read again by the shared activation-cost sequence, the effect is the
/// ordinary `setClassLevel` action and the restriction is the conjunction of
/// the sorcery timing and the `classLevelIs` atom of the condition language.
/// A cost the activation schema cannot represent fails at its own state.
pub(crate) fn compile_class_level_up_line(
    input: &AbilityInput<'_>,
    level: i64,
) -> CanonicalParseOutcome {
    match lower_class_level_up(input, level) {
        Ok((rule, trace)) => CanonicalParseOutcome::Parsed {
            draft: draft(
                rule,
                &[
                    "Recognize the Class level header of a Class face (CR 716.2a)",
                    "Read its cost with the shared activation-cost sequence",
                    "Set the Class level with the ordinary setClassLevel action",
                    "Restrict activation to sorcery timing at level N-1 (CR 716.2a)",
                    &trace,
                ],
            ),
            recognizer: RecognizerProvenance::Native,
        },
        Err(failure) => CanonicalParseOutcome::Failed {
            failure,
            recognizer: RecognizerProvenance::Native,
        },
    }
}

fn lower_class_level_up(
    input: &AbilityInput<'_>,
    level: i64,
) -> Result<(Value, String), MachineFailure> {
    let mut cursor = OracleTokenCursor::new("class-level-up", input.tokens);
    cursor.enter("class.level-up.costs");
    let costs = recognize_named_activation_cost_sequence(&mut cursor, input.name_links)?;
    cursor.enter("class.level-up.separator");
    cursor.consume(":")?;
    cursor.enter("class.level-up.keyword");
    cursor.consume("level")?;
    cursor.enter("class.level-up.level");
    let printed = cursor.consume_type("quantity")?.raw.parse::<i64>().ok();
    cursor.require(
        printed == Some(level) && level >= 2,
        "the announced Class level (2 or greater)",
    )?;
    cursor.enter("class.level-up.complete");
    cursor.finish()?;
    // The source of a level-up is the Class permanent itself.
    cursor.enter("class.level-up.source-zone");
    let zones = costs.source_zone_requirements();
    cursor.require(
        !zones.hand && !zones.graveyard,
        "costs paid by a Class on the battlefield",
    )?;
    let lowered = lower_activation_cost_list(&mut cursor, &costs.costs)?;
    let decisions = lower_activation_cost_decisions(&costs);
    let mut rule = json!({
        "kind": "activatedAbility",
        "source": self_ref(),
        "costs": lowered,
        "effects": [{
            "kind": "setClassLevel",
            "object": self_ref(),
            "value": level,
        }],
        "activationCondition": {
            "kind": "and",
            "operands": [
                { "kind": "sorceryTiming" },
                { "kind": "classLevelIs", "object": self_ref(), "value": level - 1 },
            ],
        },
    });
    if !decisions.is_empty() {
        rule["declaration"] = json!({
            "kind": "castingDeclaration",
            "decisions": decisions,
        });
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok((rule, trace))
}

/// The playable rules of one parsed ability rule: the rule itself, or every
/// rule of a keyword expansion with the keyword's provenance attached.
pub(crate) fn keyword_expansion_rules(rule: &Value) -> Vec<Value> {
    if rule["kind"].as_str() != Some(KEYWORD_EXPANSION_KIND) {
        return vec![rule.clone()];
    }
    let Some(parts) = rule["rules"].as_array() else {
        // A malformed expansion stays unexecutable instead of vanishing.
        return vec![rule.clone()];
    };
    let placement = rule
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| !EXPANSION_FIELDS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Vec<_>>();
    parts
        .iter()
        .enumerate()
        .map(|(part, inner)| {
            let mut inner = inner.clone();
            if let Some(fields) = inner.as_object_mut() {
                for (key, value) in &placement {
                    fields.insert(key.clone(), value.clone());
                }
                let mut provenance = json!({
                    "keyword": rule["keyword"],
                    "parameters": rule["parameters"],
                    "rulesSection": rule["definition"]["rulesSection"],
                    "templateVersion": rule["definition"]["templateVersion"],
                    "part": part,
                });
                if let Some(action) = rule.get("namedAction") {
                    provenance["namedAction"] = action.clone();
                }
                fields.insert(KEYWORD_PROVENANCE_FIELD.to_string(), provenance);
            }
            inner
        })
        .collect()
}

#[cfg(test)]
#[path = "keyword_template_expansion_tests.rs"]
mod tests;
