//! Lowers a typed parameterized keyword (CR 702) into ordinary primitives.
//!
//! The keyword's definition is expanded with the printed parameter into the
//! rule kinds the engine already executes for printed text: a triggered
//! ability, a casting-time optional additional cost, a casting-cost static
//! ability, or an intrinsic keyword whose runtime the engine already owns.
//! No keyword introduces a new operation; an unsupported parameter fails.
//!
//! A keyword whose CR definition the ordinary parser compiles to the same
//! executable rules belongs to the template catalog instead
//! (`keyword-templates-v1.json`, `keyword_template_expansion.rs`). The
//! keywords left here either have an intrinsic engine rule (toxic,
//! annihilator) or a definition the shared grammar does not compile yet;
//! `docs/oracle-keyword-templates.md` lists the reason for each.
use super::super::*;
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn claims_parameterized_keyword_family(
    input: &AbilityInput<'_>,
) -> bool {
    parameterized_keyword_starts(input.tokens).is_some()
}

fn count_parameter(
    cursor: &OracleTokenCursor<'_>,
    node: &ParameterizedKeywordNode,
) -> MachineResult<i64> {
    match node.parameter {
        KeywordParameterNode::Count(value) => Ok(value),
        _ => Err(cursor.fail("a positive keyword count")),
    }
}

fn cost_parameter<'a>(
    cursor: &OracleTokenCursor<'_>,
    node: &'a ParameterizedKeywordNode,
) -> MachineResult<&'a ResourcePaymentNode> {
    match &node.parameter {
        KeywordParameterNode::Cost(cost) => Ok(cost),
        _ => Err(cursor.fail("a keyword cost")),
    }
}

/// The keyword's cost as its controller pays it.
fn paid_cost_parameter(
    cursor: &OracleTokenCursor<'_>,
    node: &ParameterizedKeywordNode,
) -> MachineResult<Value> {
    lower_payable_resource_payment(
        cursor,
        cost_parameter(cursor, node)?,
        ResourcePaymentPayer::ActivationController,
    )
}

fn keyword_ability(ability: Value) -> Value {
    json!({ "kind": "keywordAbility", "source": self_ref(), "ability": ability })
}

/// CR 509.3c: this creature becomes blocked (once per combat).
fn became_blocked() -> Value {
    json!({ "kind": "permanentBecameBlocked", "object": self_ref() })
}

/// CR 702.130a: whenever this creature becomes blocked, defending player
/// loses N life. The engine binds the defending player as the triggering one.
fn afflict_rule(count: i64) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": self_ref(),
        "event": became_blocked(),
        "effects": [{
            "kind": "loseLife",
            "player": { "kind": "triggeringPlayer" },
            "amount": integer(count),
        }],
    })
}

/// CR 702.24a: put an age counter on this permanent, then pay the cost once
/// for each age counter on it or sacrifice it. A mana cost is repeated per age
/// counter; a life payment is multiplied by their number.
fn cumulative_upkeep_rule(
    cursor: &OracleTokenCursor<'_>,
    cost: &ResourcePaymentNode,
) -> MachineResult<Value> {
    let age_counters = json!({ "kind": "countCounters", "object": self_ref(), "counter": "age" });
    let payment = match cost {
        ResourcePaymentNode::Mana(mana) => json!({
            "kind": "payMana",
            "manaCost": mana.as_oracle_cost(),
            "times": age_counters,
        }),
        ResourcePaymentNode::Life(life) => {
            let life = life
                .fixed_amount()
                .filter(|amount| *amount > 0)
                .ok_or_else(|| cursor.fail("a positive fixed cumulative upkeep life payment"))?;
            let amount = if life == 1 {
                age_counters
            } else {
                json!({ "kind": "multiply", "left": integer(life), "right": age_counters })
            };
            json!({ "kind": "payLife", "player": controller(), "amount": amount })
        }
        ResourcePaymentNode::PlayerCounters(_) => {
            return Err(cursor.fail("a mana or life cumulative upkeep payment"));
        }
    };
    let age_counter = json!({
        "kind": "putCounters",
        "permanent": self_ref(),
        "counter": "age",
        "count": integer(1),
    });
    Ok(upkeep_payment_rule(
        None,
        vec![age_counter],
        "cumulativeUpkeepPayment",
        payment,
    ))
}

/// The shared upkeep program of CR 702.24a and 702.30a: optional effects,
/// then the controller may pay the cost; if it is not paid, sacrifice this.
fn upkeep_payment_rule(
    condition: Option<Value>,
    mut effects: Vec<Value>,
    payment_id: &str,
    payment: Value,
) -> Value {
    effects.push(json!({
        "kind": "tryPayCost",
        "id": payment_id,
        "player": controller(),
        "cost": payment,
    }));
    effects.push(json!({
        "kind": "conditional",
        "condition": {
            "kind": "costWasPaid",
            "decisionId": payment_id,
            "required": true,
            "value": false,
        },
        "then": [{ "kind": "sacrificePermanent", "permanent": self_ref() }],
        "else": [],
    }));
    let mut rule = json!({
        "kind": "triggeredAbility",
        "source": self_ref(),
        "event": { "kind": "stepBegan", "player": controller(), "step": "upkeep" },
        "effects": effects,
    });
    if let Some(condition) = condition {
        rule["condition"] = condition;
    }
    rule
}

/// CR 702.30a: at the beginning of your upkeep, if this came under your
/// control since the beginning of your last upkeep, sacrifice it unless you
/// pay [cost]. The intervening condition is the engine's control-history fact.
fn echo_rule(cost: Value) -> Value {
    upkeep_payment_rule(
        Some(json!({ "kind": "sourceNeedsEcho" })),
        Vec::new(),
        "echoPayment",
        cost,
    )
}

/// CR 702.27a: an optional additional cost; the engine returns the spell to
/// its owner's hand when the `buyback` mode was chosen (CR 702.27a).
fn buyback_rule(cost: Value) -> Value {
    let paid = buyback_paid();
    buyback_declaration(
        Vec::new(),
        json!({
            "kind": "conditional",
            "condition": paid,
            "then": [cost],
            "else": [],
        }),
    )
}

fn buyback_paid() -> Value {
    selection("buybackMode", "buyback")
}

/// `Buyback—COSTS.`: the printed actions are ordinary additional-cost
/// actions, their choices declared only when buyback is announced.
fn buyback_payments_rule(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: &CostSequenceNode<PaymentActionNode>,
) -> MachineResult<Value> {
    cursor.enter("keyword.buyback.payments");
    let actions = sequence
        .costs
        .iter()
        .cloned()
        .map(|payment| project_payment_action(cursor, payment))
        .collect::<MachineResult<Vec<_>>>()?;
    let (decisions, cost) = lower_conditional_additional_cost_actions(&actions, &buyback_paid());
    Ok(buyback_declaration(decisions, cost))
}

fn buyback_declaration(choices: Vec<Value>, cost: Value) -> Value {
    let mut decisions = vec![json!({
        "id": "buybackMode",
        "kind": "chooseModes",
        "minimum": 1,
        "maximum": 1,
        "options": ["decline", "buyback"],
    })];
    decisions.extend(choices);
    json!({
        "kind": "spellAbility",
        "source": self_ref(),
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": decisions,
            "additionalCosts": [cost],
        },
        "effects": [],
    })
}

/// `Echo—COSTS.`: the upkeep payment is the shared resolution cost program
/// the controller pays (CR 702.30a, 118.3).
fn echo_payments_cost(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: &CostSequenceNode<PaymentActionNode>,
) -> MachineResult<Value> {
    cursor.enter("keyword.echo.payments");
    let program = project_resolution_cost_sequence(cursor, sequence.clone())?;
    lower_resolution_cost(&program).map_err(|expected| cursor.fail(expected))
}

/// CR 702.136a: you may have this permanent enter with an additional +1/+1
/// counter on it; if you don't, it gains haste. One typed entry replacement
/// choice applied by the engine's shared Riot choice.
fn riot_rule() -> Value {
    json!({
        "kind": "replacementEffect",
        "source": self_ref(),
        "event": { "kind": "wouldEnterBattlefield", "object": self_ref() },
        "decisions": [{
            "id": "riotChoice",
            "kind": "chooseOption",
            "options": ["+1/+1 counter", "haste"],
        }],
        "replacement": [{ "kind": "applyRiotChoice", "decisionId": "riotChoice" }],
    })
}

/// CR 702.74a: an alternative cost; the engine's evoke mode records that it
/// was paid and sacrifices the permanent when it enters. A printed mana cost
/// is one payment; `Evoke—COSTS` is read by the shared activation cost
/// sequence and each payment lowered to the alternative-cost schema the
/// casting runtime pays, in printed order (CR 601.2h).
fn evoke_ability(
    cursor: &OracleTokenCursor<'_>,
    node: &ParameterizedKeywordNode,
) -> MachineResult<Value> {
    let costs = match &node.parameter {
        KeywordParameterNode::Cost(cost) => {
            vec![lower_payable_resource_payment(
                cursor,
                cost,
                ResourcePaymentPayer::ActivationController,
            )?]
        }
        KeywordParameterNode::CostSequence(sequence) => sequence
            .costs
            .iter()
            .map(|payment| lower_alternative_cast_payment(cursor, payment))
            .collect::<MachineResult<Vec<_>>>()?,
        _ => return Err(cursor.fail("an evoke cost")),
    };
    Ok(json!({
        "kind": "alternativeCost",
        "mode": "evoke",
        "costs": costs,
    }))
}

/// CR 702.175a: an optional additional cost and an entry trigger creating a
/// 1/1 token copy when that cost was paid.
fn offspring_ability(cost: Value) -> Value {
    json!({
        "kind": "offspring",
        "cost": cost,
        "repeatable": false,
        "trigger": {
            "event": { "kind": "enterBattlefield", "object": self_ref() },
            "condition": { "kind": "offspringCostWasPaid", "spell": self_ref() },
            "effects": [{
                "kind": "createTokens",
                "controller": controller(),
                "quantity": integer(1),
                "token": {
                    "kind": "copyOf",
                    "object": self_ref(),
                    "except": [{
                        "kind": "setBasePowerToughness",
                        "power": integer(1),
                        "toughness": integer(1),
                    }],
                },
            }],
        },
    })
}

pub(in crate::oracle::canonical) fn parse_parameterized_keyword(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("parameterized-keyword", input.tokens);
    let node = recognize_parameterized_keyword(&mut cursor)?;
    cursor.enter("keyword.parameterized.lowering");
    let rule = match node.keyword {
        ParameterizedKeyword::Toxic => keyword_ability(json!({
            "kind": "toxic",
            "count": integer(count_parameter(&cursor, &node)?),
        })),
        ParameterizedKeyword::Annihilator => keyword_ability(json!({
            "kind": "annihilator",
            "quantity": integer(count_parameter(&cursor, &node)?),
        })),
        ParameterizedKeyword::Riot => riot_rule(),
        ParameterizedKeyword::Afflict => afflict_rule(count_parameter(&cursor, &node)?),
        ParameterizedKeyword::CumulativeUpkeep => {
            cumulative_upkeep_rule(&cursor, cost_parameter(&cursor, &node)?)?
        }
        ParameterizedKeyword::Buyback => match &node.parameter {
            KeywordParameterNode::Payments(sequence) => {
                buyback_payments_rule(&mut cursor, sequence)?
            }
            _ => buyback_rule(paid_cost_parameter(&cursor, &node)?),
        },
        ParameterizedKeyword::Echo => match &node.parameter {
            KeywordParameterNode::Payments(sequence) => {
                echo_rule(echo_payments_cost(&mut cursor, sequence)?)
            }
            _ => echo_rule(paid_cost_parameter(&cursor, &node)?),
        },
        ParameterizedKeyword::Evoke => keyword_ability(evoke_ability(&cursor, &node)?),
        ParameterizedKeyword::Offspring => {
            keyword_ability(offspring_ability(paid_cost_parameter(&cursor, &node)?))
        }
        ParameterizedKeyword::Affinity => {
            let KeywordParameterNode::Quality(quality) = &node.parameter else {
                return Err(cursor.fail("an affinity quality"));
            };
            let reduction = affinity_reduction(quality);
            return lower_casting_cost_reduction(input, &mut cursor, reduction).map(|mut draft| {
                draft.operations.insert(
                    0,
                    format!(
                        "Expand Affinity (CR {}) to the shared casting-cost reduction",
                        node.keyword.rules_section()
                    ),
                );
                draft
            });
        }
    };
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    let expansion = format!(
        "Expand {} (CR {}) with its printed parameter into ordinary primitives",
        node.keyword.canonical_name(),
        node.keyword.rules_section()
    );
    Ok(draft(
        rule,
        &[
            "Recognize the keyword lexeme from the shared token stream",
            "Read its parameter with the shared count, cost or collection child",
            "Validate an optional reminder against the printed parameter",
            &expansion,
            &trace,
        ],
    ))
}

/// The root items of a keyword group (CR 702.1): the shared keyword-line
/// splitter, `,` or `;` outside a reminder.
fn keyword_line_items(tokens: &[RecognizedEntity]) -> Vec<(usize, usize)> {
    keyword_line_item_ranges(tokens, 0, KeywordLineSeparators::Punctuation)
}

/// A keyword line whose items are several keywords, at least one of them a
/// parameterized keyword (`Flying, toxic 1`, `Trample, haste, annihilator
/// 1`): each item is read by the reader of its own keyword, the
/// parameterized reader or the shared parameterless/ward/protection list,
/// never by a reader of the whole line (CR 702.1).
pub(in crate::oracle::canonical) fn claims_keyword_line_with_parameterized_items(
    input: &AbilityInput<'_>,
) -> bool {
    let items = keyword_line_items(input.tokens);
    items.len() >= 2
        && items.iter().all(|(start, end)| start < end)
        && items
            .iter()
            .any(|(start, end)| parameterized_keyword_starts(&input.tokens[*start..*end]).is_some())
        && items.iter().all(|(start, _)| {
            let token = &input.tokens[*start];
            token.token_type == "keywordWord"
                || parameterized_keyword_starts(&input.tokens[*start..]).is_some()
        })
}

/// Each item of the line is compiled alone, in the same face context, and
/// must lower to keyword abilities; the line is their keyword group. An item
/// whose keyword expands to another rule kind (a trigger, a cost) has no
/// place in one keyword group and fails explicitly.
pub(in crate::oracle::canonical) fn parse_keyword_line_with_parameterized_items(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut abilities = Vec::new();
    for (start, end) in keyword_line_items(input.tokens) {
        let item = AbilityInput {
            face_name: input.face_name,
            face_type_line: input.face_type_line,
            source: input.source,
            tokens: &input.tokens[start..end],
            name_links: &[],
            name_resolution_failure: None,
        };
        let parameterized = parameterized_keyword_starts(item.tokens).is_some();
        let draft = if parameterized {
            parse_parameterized_keyword(&item)
        } else {
            parse_promoted_simple_keyword(&item)
        }
        .map_err(|failure| rebase_machine_failure(failure, start))?;
        match draft.rule["kind"].as_str() {
            Some("keywordAbility") => abilities.push(draft.rule["ability"].clone()),
            Some("keywordAbilityGroup") => abilities.extend(
                draft.rule["abilities"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned(),
            ),
            _ => {
                let mut cursor = OracleTokenCursor::new("keyword-line", input.tokens);
                cursor.enter("keyword-line.item.keyword-ability");
                cursor.advance_to(start)?;
                return Err(cursor.fail(
                    "a keyword item that lowers to a keyword ability of the line's keyword group (CR 702.1)",
                ));
            }
        }
    }
    Ok(draft(
        json!({
            "kind": "keywordAbilityGroup",
            "source": self_ref(),
            "abilities": abilities,
        }),
        &[
            "Split the keyword line at its root separators (CR 702.1)",
            "Read each item with the reader of its own keyword",
            "Group the lowered keyword abilities in printed order",
        ],
    ))
}
