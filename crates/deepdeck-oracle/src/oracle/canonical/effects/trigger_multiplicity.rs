use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) enum TriggerMultiplicityParseAttempt {
    NotClaimed,
    Parsed(CanonicalRuleDraft),
    Failed(MachineFailure),
}

/// The envelope: `if a triggered ability ...` or `if ... causes a triggered
/// ability ...`. Any other conditional sentence belongs to another family.
fn claims_trigger_multiplicity(input: &AbilityInput<'_>) -> bool {
    let word = |i: usize, expected: &str| {
        input
            .tokens
            .get(i)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    if !word(0, "if") {
        return false;
    }
    let occurrence_at =
        |i: usize| word(i, "a") && word(i + 1, "triggered") && word(i + 2, "ability");
    occurrence_at(1) || (2..input.tokens.len()).any(|i| word(i, "causes") && occurrence_at(i + 1))
}

/// Whether every numeric comparison of the predicate reads one property
/// against a printed number (`power 2 or less`, CR 208.1): the only
/// comparison the multiplicity query evaluates for its candidate.
fn compares_fixed_numbers_only(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::NumericComparison { right, .. } => {
            lower_numeric_expression(right).is_some_and(|right| right["kind"] == "integer")
        }
        ObjectPredicate::Not(operand) => compares_fixed_numbers_only(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            operands.iter().all(compares_fixed_numbers_only)
        }
        _ => !predicate.contains_numeric_comparison(),
    }
}

/// A battlefield object query as a typed `permanents` selector, with its
/// controller and owner relations relative to the ability controller.
fn lower_permanent_query(
    cursor: &OracleTokenCursor<'_>,
    related: &RelatedObjectQueryNode,
) -> MachineResult<Value> {
    let query = &related.objects;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent)
            && domain_filter_is_representable(&query.predicate),
        "a representable permanent predicate",
    )?;
    cursor.require(
        !query.predicate.contains_numeric_comparison()
            || compares_fixed_numbers_only(&query.predicate),
        "a characteristic predicate without an unbound numeric comparison",
    )?;
    let mut selector =
        json!({"kind":"permanents","where":lower_permanent_object_predicate(&query.predicate)});
    if let Some(scope) = query.controller {
        selector["controller"] = lower_object_controller_scope(scope);
    }
    if let Some(scope) = related.ownership {
        cursor.require(
            !matches!(
                scope,
                ObjectOwnershipScope::OpponentOfAbilityController
                    | ObjectOwnershipScope::EventPlayer
            ),
            "ownership relative to the ability controller, not an unsupported owner player-set",
        )?;
        selector["ownership"] = json!(match scope {
            ObjectOwnershipScope::AbilityController => "owned",
            ObjectOwnershipScope::NotAbilityController => "notOwned",
            ObjectOwnershipScope::OpponentOfAbilityController
            | ObjectOwnershipScope::EventPlayer => unreachable!("validated owner relation"),
        });
    }
    Ok(selector)
}

pub(in crate::oracle::canonical) fn try_parse_trigger_multiplicity(
    input: &AbilityInput<'_>,
) -> TriggerMultiplicityParseAttempt {
    if !type_line_has_permanent_card_type(input.face_type_line)
        || !claims_trigger_multiplicity(input)
    {
        return TriggerMultiplicityParseAttempt::NotClaimed;
    }
    let mut cursor = OracleTokenCursor::new("trigger-multiplicity", input.tokens);
    let result = (|| {
        let node = recognize_trigger_multiplicity(&mut cursor)?;
        cursor.enter("trigger-multiplicity.source-domain");
        let mut sources = lower_permanent_query(&cursor, &node.sources)?;
        if node.exclude_source {
            sources["excludeSource"] = json!(true);
        }
        let mut modifier = json!({"kind":"multiplyTriggeredAbility","sources":sources,
            "additionalTriggers":node.additional});
        if let Some(cause) = &node.cause {
            cursor.enter("trigger-multiplicity.cause-domain");
            let object = lower_permanent_query(&cursor, &cause.object)?;
            // The causing event is a typed record kind of the event model;
            // its object is matched with the same effective selector service.
            let kind = match cause.event {
                TriggerCauseEvent::Entered => "permanentEntered",
                TriggerCauseEvent::Attacked => "declaredAttacker",
            };
            modifier["eventWhere"] = json!({"kind":kind,"object":object});
        }
        Ok(draft(
            json!({"kind":"staticAbility","source":self_ref(),"activeWhile":active_while_battlefield(),
            "modifiers":[modifier]}),
            &[
                "Read a trigger-occurrence modification envelope",
                "Compose the source and causing-object queries with typed controller and owner relations",
                "Reuse the generic trigger multiplicity modifier",
            ],
        ))
    })();
    match result {
        Ok(rule) => TriggerMultiplicityParseAttempt::Parsed(rule),
        Err(error) => TriggerMultiplicityParseAttempt::Failed(error),
    }
}
