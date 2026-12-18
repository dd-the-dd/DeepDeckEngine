use super::super::*;
use crate::oracle::syntax::AbilityInput;

fn token_is(input: &AbilityInput<'_>, index: usize, expected: &str) -> bool {
    input
        .tokens
        .get(index)
        .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
}

/// Claims the structural `as SOURCE enters, [look at ... hand, then] choose
/// ... card name` family: `enters ,`, an optional look preface ending in
/// `, then`, `choose a|an|any` and the `card name` head before the sentence
/// ends. The source width and the shared card-name domain remain
/// owned by the FSM, which fails explicitly on any other domain.
pub(in crate::oracle::canonical) fn claims_promoted_as_enters_named_object_choice_family(
    input: &AbilityInput<'_>,
) -> bool {
    if !token_is(input, 0, "as") {
        return false;
    }
    let tokens = input.tokens;
    (0..tokens.len().saturating_sub(4)).any(|enters| {
        if !(tokens[enters].raw.eq_ignore_ascii_case("enters") && tokens[enters + 1].raw == ",") {
            return false;
        }
        // `look at ..., then`: the choice starts after the preface's `then`
        // when the preface stays inside the sentence.
        let start = if tokens[enters + 2].raw.eq_ignore_ascii_case("look") {
            let Some(then) = tokens[enters + 2..]
                .iter()
                .take_while(|token| token.raw != ".")
                .position(|token| token.raw.eq_ignore_ascii_case("then"))
            else {
                return false;
            };
            enters + 2 + then - 1
        } else {
            enters
        };
        let Some(window) = tokens.get(start + 2..start + 4) else {
            return false;
        };
        let window = [&tokens[start], &tokens[start + 1], &window[0], &window[1]];
        window[2].raw.eq_ignore_ascii_case("choose")
            && ["a", "an", "any"]
                .iter()
                .any(|article| window[3].raw.eq_ignore_ascii_case(article))
            && tokens[start + 4..]
                .iter()
                .take_while(|token| token.raw != ".")
                .collect::<Vec<_>>()
                .windows(2)
                .any(|pair| {
                    pair[0].raw.eq_ignore_ascii_case("card")
                        && pair[1].raw.eq_ignore_ascii_case("name")
                })
    })
}

pub(in crate::oracle::canonical) fn claims_promoted_chosen_name_spell_tax_family(
    input: &AbilityInput<'_>,
) -> bool {
    token_is(input, 0, "spells")
        && token_is(input, 1, "with")
        && token_is(input, 2, "the")
        && token_is(input, 3, "chosen")
        && token_is(input, 4, "name")
        && token_is(input, 5, "cost")
}

/// Claims `Activated abilities of ... can't be activated`: the structural
/// head and the prohibition verb phrase at top level. Cost changes to the
/// same abilities (`... cost {2} more to activate`) are another family.
pub(in crate::oracle::canonical) fn claims_promoted_activation_prohibition_family(
    input: &AbilityInput<'_>,
) -> bool {
    token_is(input, 0, "activated")
        && token_is(input, 1, "abilities")
        && token_is(input, 2, "of")
        && input.tokens.windows(3).any(|window| {
            window[0].raw.eq_ignore_ascii_case("can't")
                && window[1].raw.eq_ignore_ascii_case("be")
                && window[2].raw.eq_ignore_ascii_case("activated")
        })
}

fn lower_player(reference: &LocalPlayerReference) -> Value {
    match reference {
        LocalPlayerReference::Controller => controller(),
        LocalPlayerReference::ControllerOf(_)
        | LocalPlayerReference::ControllerOfQualified(_)
        | LocalPlayerReference::Bound(_) => {
            unreachable!("card-name entry choices bind the entering object's controller")
        }
    }
}

fn lower_card_name_domain(domain: &CardNameDomainNode) -> Value {
    domain
        .predicate
        .as_ref()
        .map_or(Value::Null, lower_card_object_predicate)
}

fn lower_stored_card_name(predicate: ChosenCardNamePredicateNode) -> Value {
    json!({
        "kind": "nameEquals",
        "value": {
            "kind": "storedDecision",
            "object": self_ref(),
            "decisionId": lower_choice_binding(predicate.binding),
        },
    })
}

/// `choose a [CHARACTERISTICS] card name` while an effect program resolves
/// (CR 608.2d, 201.3): the controller names a card whose characteristics
/// satisfy the shared card predicate. The name is recorded under the
/// resolution card-name decision that `with the chosen name` reads; the
/// card-context validator proves one producer and a consumer per rule.
pub(in crate::oracle::canonical) fn lower_resolution_card_name_choice(
    domain: &CardNameDomainNode,
) -> Value {
    json!({
        "kind": "chooseCardName",
        "id": crate::oracle::contextual_binding::RESOLUTION_CARD_NAME_DECISION,
        "player": controller(),
        "where": lower_card_name_domain(domain),
    })
}

fn trace(cursor: &OracleTokenCursor<'_>) -> String {
    cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ")
}

pub(in crate::oracle::canonical) fn parse_promoted_as_enters_named_object_choice(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("as-enters-card-name-choice", input.tokens);
    let node = recognize_as_enters_card_name_choice(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    )?;
    cursor.enter("as-enters-card-name-choice.binding-validation");
    cursor.require(
        node.source == LocalObjectReference::SourceSelf,
        "the entering source object",
    )?;
    cursor.require(
        node.choice.binding == ChoiceBinding::CardName,
        "a card-name choice binding",
    )?;

    let _asserted_source_type = node.asserted_source_type;
    let decision_id = lower_choice_binding(node.choice.binding);
    // Entry replacement choices are made by the entering object's controller
    // in the established primitive contract. Validate the typed player now,
    // while preserving that stable IR shape.
    let _choice_player = lower_player(&node.choice.player);
    let domain = lower_card_name_domain(&node.choice.domain);
    let transition_trace = trace(&cursor);
    Ok(draft(
        json!({
            "kind": "replacementEffect",
            "source": self_ref(),
            "event": {
                "kind": "wouldEnterBattlefield",
                "object": self_ref(),
            },
            "decisions": [{
                "id": decision_id,
                "kind": "chooseCardName",
                "where": domain,
                "lookAtOpponentHand": node.looks_at_opponent_hand,
            }],
            "replacement": [{
                "kind": "storeDecision",
                "decisionId": decision_id,
            }],
        }),
        &[
            "Recognize the entering source without reparsing text",
            "Bind a free card-name decision independently from lexical name resolution",
            "Persist the typed choice on the entering object",
            &transition_trace,
        ],
    ))
}

pub(in crate::oracle::canonical) fn parse_promoted_chosen_name_spell_tax(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("chosen-name-spell-tax", input.tokens);
    let node = recognize_chosen_name_spell_tax(&mut cursor)?;
    cursor.enter("chosen-name-spell-tax.binding-validation");
    cursor.require(
        node.predicate.binding == ChoiceBinding::CardName,
        "the stored card-name choice",
    )?;
    let transition_trace = trace(&cursor);
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [{
                "kind": "additionalCastingCost",
                "players": { "kind": "eachPlayer" },
                "where": lower_stored_card_name(node.predicate),
                "cost": {
                    "kind": "payMana",
                    "manaCost": node.cost.as_oracle_cost(),
                },
            }],
        }),
        &[
            "Resolve a stored card-name predicate through the shared choice binding",
            "Delegate the variable tax to the mana-cost automaton",
            "Lower one atomic additional-casting-cost modifier",
            &transition_trace,
        ],
    ))
}

pub(in crate::oracle::canonical) fn parse_promoted_activation_prohibition(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("activation-prohibition", input.tokens);
    let node = recognize_activation_prohibition(&mut cursor)?;
    cursor.enter("activation-prohibition.sources");
    let (source_where, source_controller) = match &node.sources {
        ActivationSourcesNode::ChosenName(predicate) => {
            cursor.require(
                predicate.binding == ChoiceBinding::CardName,
                "the stored card-name choice",
            )?;
            (lower_stored_card_name(*predicate), None)
        }
        ActivationSourcesNode::Permanents(objects) => {
            // The shared collection's controller relation (`your opponents
            // control`, `you control`) is relative to the static's
            // controller; another player reference has no static binding.
            cursor.require(
                objects.controller.is_none_or(|scope| {
                    matches!(
                        scope,
                        ObjectControllerScope::AbilityController
                            | ObjectControllerScope::NotAbilityController
                            | ObjectControllerScope::OpponentOfAbilityController
                    )
                }),
                "a source controller relation relative to the static's controller",
            )?;
            (
                lower_permanent_object_predicate(&objects.predicate),
                objects.controller.map(lower_object_controller_scope),
            )
        }
    };
    let ability_predicate = if node.excludes_mana_abilities {
        not(json!({ "kind": "isManaAbility" }))
    } else {
        Value::Null
    };
    let mut abilities = json!({
        "kind": "activatedAbilities",
        "sourceWhere": source_where,
        "where": ability_predicate,
    });
    if let Some(controller) = source_controller {
        abilities["sourceController"] = controller;
    }
    let transition_trace = trace(&cursor);
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [{
                "kind": "prohibitActivation",
                "abilities": abilities,
            }],
        }),
        &[
            "Read the sources as a stored card-name predicate or a shared permanent collection",
            "Select activated abilities independently from their sources",
            "Model the mana-ability exception as a negated ability predicate",
            "Lower one atomic activation prohibition",
            &transition_trace,
        ],
    ))
}
