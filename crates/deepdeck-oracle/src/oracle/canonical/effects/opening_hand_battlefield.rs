use super::super::*;
use crate::oracle::syntax::AbilityInput;

fn word_at(input: &AbilityInput<'_>, index: usize, expected: &str) -> bool {
    input
        .tokens
        .get(index)
        .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
}

/// Claims the pregame opening-hand frame (CR 103.6) from its structural
/// introducer: `If SOURCE is in your opening hand,` or `You may ACTION`
/// whose card the ability names in its opening hand. The complete
/// condition, action, origin, anaphora and the `If you do` program remain
/// owned by the frame automaton and the shared effect program, so a claimed
/// near miss produces a local diagnostic instead of falling through to
/// another frame.
pub(in crate::oracle::canonical) fn claims_promoted_opening_hand_battlefield_family(
    input: &AbilityInput<'_>,
) -> bool {
    let names_opening_hand = input.tokens.windows(2).any(|window| {
        window[0].raw.eq_ignore_ascii_case("opening")
            && window[1].token_type == "zoneWord"
            && window[1].raw.eq_ignore_ascii_case("hand")
    });
    if !names_opening_hand {
        return false;
    }
    let conditional = input.tokens.first().is_some_and(|token| {
        token.token_type == "logicWord" && token.raw.eq_ignore_ascii_case("if")
    }) && source_reference_starts_at(
        1,
        input.tokens.get(1).map(|token| token.raw.as_str()),
        input.name_links,
        input.name_resolution_failure,
    );
    let permission = word_at(input, 0, "you")
        && word_at(input, 1, "may")
        && ["reveal", "exile", "begin"]
            .iter()
            .any(|verb| word_at(input, 2, verb));
    conditional || permission
}

/// The `If you do` program's recognition context: the shared program
/// lowering owns its conditional sentences and `unless` frames.
fn outcome_context() -> EffectRecognitionContext {
    EffectRecognitionContext::default()
        .with_sentence_conditionals()
        .with_unless_frames()
}

pub(in crate::oracle::canonical) fn parse_promoted_opening_hand_battlefield(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield", input.tokens);
    // The resolved source names are readable in the whole ability, its
    // `If you do` program included.
    cursor.replace_source_names(Some(input.name_links.into()));
    let node =
        recognize_opening_hand_frame(&mut cursor, input.name_links, input.name_resolution_failure)?;
    let frame_end = cursor.position();
    cursor.enter("pregame.opening-hand.validation");
    cursor.require(
        node.condition_source
            .as_ref()
            .is_none_or(|source| *source == LocalObjectReference::SourceSelf),
        "the current card as the opening-hand object",
    )?;
    cursor.require(
        node.object == LocalObjectReference::SourceSelf,
        "the opening-hand card itself as the object of the pregame action",
    )?;
    let Some(outcome_start) = node.outcome_start else {
        // CR 103.6a: beginning the game with the card on the battlefield is
        // an action complete in itself; any other pregame action exists
        // only for the program its `If you do` runs.
        cursor.enter("pregame.opening-hand.outcome-required");
        cursor.require(
            node.action == PregameActionNode::BeginOnBattlefield,
            "an `If you do` program after a pregame action that has no rules effect of its own (CR 103.6b)",
        )?;
        if node.not_starting_player || node.entering_counters.is_some() {
            let ability = opening_hand_action(&mut cursor, &node, Vec::new())?;
            let trace = frame_trace(&cursor);
            return Ok(draft(
                json!({
                    "kind": "keywordAbility",
                    "source": self_ref(),
                    "ability": ability,
                }),
                &[
                    "Resolve the opening-hand object through the shared source-reference machine",
                    "Bind the action's condition and the permanent's counters (CR 103.6a, 122.6)",
                    &trace,
                ],
            ));
        }
        let trace = frame_trace(&cursor);
        return Ok(draft(
            json!({
                "kind": "keywordAbility",
                "source": self_ref(),
                "ability": { "kind": "openingHandBattlefield" },
            }),
            &[
                "Resolve the opening-hand object through the shared source-reference machine",
                "Bind the later pronoun to the same source object",
                "Recognize the optional pregame battlefield move",
                "Lower to the existing openingHandBattlefield primitive",
                &trace,
            ],
        ));
    };
    debug_assert_eq!(outcome_start, frame_end);
    // `If you do, PROGRAM.` (CR 608.2c): the shared effect program, whose
    // delayed triggers (`at the beginning of the first upkeep`, `when each
    // opponent casts their first spell of the game`) are read by the shared
    // created-rule grammar and installed when the action is taken.
    cursor.enter("pregame.opening-hand.program");
    let program = recognize_effect_program_with_context(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
        &outcome_context(),
    )?;
    cursor.enter("pregame.opening-hand.program-end");
    cursor.finish()?;
    let lowered = lower_effect_program_with_context(
        &mut cursor,
        &program,
        EffectSequenceLoweringContext::NoExternalX,
    )?;
    cursor.enter("pregame.opening-hand.program-declarations");
    // Nothing is on the stack before the game begins: the program has no
    // casting declaration in which to choose targets or modes (CR 103.6,
    // 601.2c). A delayed trigger declares its own when it triggers.
    cursor.require(
        lowered.decisions.is_empty(),
        "an `If you do` program that declares no target or choice before the game begins (CR 103.6)",
    )?;
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one executable action in the `If you do` program",
    )?;
    let ability = opening_hand_action(&mut cursor, &node, lowered.effects)?;
    let trace = frame_trace(&cursor);
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": ability,
        }),
        &[
            "Resolve the opening-hand object through the shared source-reference machine",
            "Recognize the pregame action and the opening hand it is taken from (CR 103.6)",
            "Read the `If you do` program with the shared effect program",
            "Lower its delayed triggers with the shared created-rule lowering",
            &trace,
        ],
    ))
}

/// `{ kind: openingHandAction, action, condition?, counters?, effects }`:
/// the condition under which the action is offered (CR 103.6) and the
/// counters the permanent begins the game with (CR 122.6).
fn opening_hand_action(
    cursor: &mut OracleTokenCursor<'_>,
    node: &OpeningHandFrameNode,
    effects: Vec<Value>,
) -> MachineResult<Value> {
    let mut ability = json!({
        "kind": "openingHandAction",
        "action": node.action.runtime_name(),
        "effects": effects,
    });
    if node.not_starting_player {
        ability["condition"] = json!({
            "kind": "not",
            "operand": { "kind": "playerWasStartingPlayer", "player": controller() },
        });
    }
    if let Some(counters) = &node.entering_counters {
        cursor.enter("pregame.opening-hand.entering-counter-count");
        // No object has a value before the game: only a written number of
        // counters exists there (CR 107.1).
        let count = match &counters.count {
            NumericExpression::Atom(NumericAtom::Integer(count)) => Some(json!(count)),
            _ => None,
        };
        let count = cursor.require_value(count, "a written number of counters")?;
        ability["counters"] = json!([{
            "counter": counters.counter.as_str(),
            "count": { "kind": "integer", "value": count },
        }]);
    }
    Ok(ability)
}

fn frame_trace(cursor: &OracleTokenCursor<'_>) -> String {
    cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ")
}

#[cfg(test)]
#[path = "opening_hand_battlefield_tests.rs"]
mod tests;
