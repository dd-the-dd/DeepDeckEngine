//! Declarations a spell ability's own decisions expand into.

use super::super::super::*;
use declaration_result::DeclarationReadFailure as Failure;

impl GameEngine {
    /// Expands each declaration by every number a `chooseNumber` decision allows.
    fn choose_number_declarations<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decision: &Value,
        id: &String,
        assignments: Vec<CastingDeclaration>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        let minimum = integer_value(&decision["minimum"])
            .or_else(|| self.numeric_expression(&decision["minimum"], controller_id))
            .ok_or(Failure::GrammarRejected)?;
        // A written maximum that cannot be evaluated as X is announced is
        // refused, never read as no maximum (CR 107.3, 601.2b).
        let explicit_maximum = decision
            .get("maximum")
            .filter(|maximum| !maximum.is_null())
            .map(|maximum| {
                integer_value(maximum)
                    .or_else(|| self.numeric_expression(maximum, controller_id))
                    .ok_or(Failure::GrammarRejected)
            })
            .transpose()?;
        // An X paid as {X} of the mana cost (CR 601.2f) is bounded by the
        // mana available plus the generic reductions the declaration
        // already announced (`{2} less for each card exiled this way`).
        let paid_by_mana_x = id == "xValue" && card.mana_cost.contains("{X}");
        // An announced number is not looked for: its payment decides.
        let stated = action_selection_frame::stated_number(self, card, id);
        let budget = if let Some(stated) = stated {
            Some(i32::try_from(stated).unwrap_or(i32::MAX))
        } else if action_selection_frame::lowest_number(self, id) {
            Some(i32::MAX)
        } else if paid_by_mana_x
            || (explicit_maximum.is_none()
                && (id == "xValue" || id == casting_cost::ADDITIONAL_COST_REPETITIONS_DECISION))
        {
            Some(resolve_budget(controller_id, Some(card)).map_err(Failure::Dependency)? as i32)
        } else {
            None
        };
        let mut next = Vec::new();
        for assignment in &assignments {
            // CR 107.3: one announced number is the same number in every
            // rule of the face that declares it; it is never re-announced.
            if let Some(announced) = assignment.decisions.get(id).and_then(Value::as_i64) {
                if announced >= i64::from(minimum)
                    && explicit_maximum.is_none_or(|maximum| announced <= i64::from(maximum))
                {
                    next.push(assignment.clone());
                }
                continue;
            }
            let budget = budget.map(|budget| {
                if paid_by_mana_x {
                    budget.saturating_add(self.declared_cost_reduction_allowance(
                        card,
                        controller_id,
                        &assignment.decisions,
                    ))
                } else {
                    budget
                }
            });
            let maximum = match (explicit_maximum, budget) {
                // `X can't be greater than N` (CR 107.3) bounds the
                // announced X; when X is paid as {X} of the mana cost, what
                // can be paid still bounds it. An X the mana cost does not
                // pay keeps its explicit maximum alone.
                (Some(maximum), Some(budget)) if paid_by_mana_x => maximum.min(budget),
                (Some(maximum), _) => maximum,
                (None, Some(budget)) => budget,
                (None, None) => (MAX_DECLARATION_OPTIONS - 1) as i32,
            };
            for value in action_selection_frame::open_numbers(self, card, id, minimum, maximum) {
                let mut expanded = assignment.clone();
                expanded.decisions.insert(id.clone(), Value::from(value));
                next.push(expanded);
                if next.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            if next.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }
        Ok(next)
    }

    /// Expands each declaration by every mode selection a `chooseModes` decision allows.
    fn choose_modes_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decision: &Value,
        id: &String,
        assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        let mut next = Vec::new();
        for assignment in &assignments {
            let minimum = usize::try_from(
                self.numeric_expression_with_source_and_decisions(
                    &decision["minimum"],
                    controller_id,
                    None,
                    &assignment.decisions,
                )
                .ok_or(Failure::GrammarRejected)?,
            )
            .ok()
            .ok_or(Failure::GrammarRejected)?;
            let maximum = usize::try_from(
                self.numeric_expression_with_source_and_decisions(
                    &decision["maximum"],
                    controller_id,
                    None,
                    &assignment.decisions,
                )
                .ok_or(Failure::GrammarRejected)?,
            )
            .ok()
            .ok_or(Failure::GrammarRejected)?;
            if maximum < minimum {
                return Err(Failure::GrammarRejected);
            }
            let selections = mode_selections(
                decision["options"]
                    .as_array()
                    .ok_or(Failure::GrammarRejected)?,
                minimum,
                maximum,
                decision["allowRepeated"].as_bool().unwrap_or(false),
            );
            // CR 700.2i: pawprint modes total at most the budget's symbols.
            let selections =
                within_mode_weight_budget(decision, selections).ok_or(Failure::GrammarRejected)?;
            let selections = selections
                .into_iter()
                .filter(|modes| action_selection_frame::modes_open(self, card, modes))
                .collect::<Vec<_>>();
            for selection in &selections {
                let mut expanded = assignment.clone();
                expanded.decisions.insert(id.clone(), selection.clone());
                next.push(expanded);
                if next.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            next.extend(keyword_programs::entwined_mode_declarations(
                card,
                decision,
                &id,
                assignment,
                &selections,
            ));
            if next.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }
        Ok(next)
    }

    /// Expands each declaration by every option of a `chooseOption` decision.
    fn choose_option_declarations<E>(
        &self,
        controller_id: &str,
        decision: &Value,
        id: &String,
        assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        let mut next = Vec::new();
        for assignment in &assignments {
            // An announcement inside a declined or other branch is not made.
            if decision.get("condition").is_some_and(|condition| {
                !self.condition_value(condition, controller_id, &assignment.decisions)
            }) {
                next.push(assignment.clone());
                continue;
            }
            for option in decision["options"]
                .as_array()
                .ok_or(Failure::GrammarRejected)?
            {
                let mut expanded = assignment.clone();
                expanded.decisions.insert(id.clone(), option.clone());
                next.push(expanded);
                if next.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            if next.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }
        Ok(next)
    }

    /// Expands each declaration by every legal target or object choice.
    #[allow(clippy::too_many_arguments)]
    fn choose_targets_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        rule: &Value,
        decision: &Value,
        id: &String,
        assignments: Vec<CastingDeclaration>,
        staging: Option<TargetStaging<'_>>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        let is_target_choice = value_kind(decision) == Some("chooseTargets");
        let mut next = Vec::new();
        for assignment in assignments {
            let candidates = self
                .selection_candidates_with_decisions(
                    controller_id,
                    &decision["candidates"],
                    &assignment.decisions,
                    is_target_choice,
                )
                .ok_or(Failure::GrammarRejected)?;
            let (minimum_value, maximum_value) = if is_target_choice {
                (
                    self.numeric_expression_with_source_and_decisions(
                        &decision["minimum"],
                        controller_id,
                        None,
                        &assignment.decisions,
                    )
                    .ok_or(Failure::GrammarRejected)?,
                    self.numeric_expression_with_source_and_decisions(
                        &decision["maximum"],
                        controller_id,
                        None,
                        &assignment.decisions,
                    )
                    .ok_or(Failure::GrammarRejected)?,
                )
            } else {
                let quantity = chosen_object_costs::declared_chosen_quantity(
                    &decision["quantity"],
                    &assignment.decisions,
                )
                .ok_or(Failure::GrammarRejected)?;
                (quantity, quantity)
            };
            let minimum = usize::try_from(minimum_value)
                .ok()
                .ok_or(Failure::GrammarRejected)?;
            let maximum = usize::try_from(maximum_value)
                .ok()
                .ok_or(Failure::GrammarRejected)?
                .min(MAX_DECLARATION_OPTIONS);
            let is_active = decision.get("condition").is_none_or(|condition| {
                self.condition_value(condition, controller_id, &assignment.decisions)
            });
            if !is_active {
                next.push(assignment);
                continue;
            }
            // CR 601.2c: a multi-object slot nothing else reads before
            // resolution is chosen while the spell is cast.
            if is_target_choice
                && let Some(staging) = staging
                && let Some(staged) = self.stage_target_slot(
                    card,
                    controller_id,
                    rule,
                    decision,
                    &assignment,
                    minimum,
                    maximum,
                    staging,
                )
            {
                next.extend(staged);
                if next.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
                continue;
            }
            if maximum < minimum {
                continue;
            }
            for count in minimum..=maximum.min(candidates.len()) {
                for selection in Self::target_selections(
                    &candidates,
                    count,
                    MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
                )
                .into_iter()
                .filter(|selection| {
                    decision
                        .get("selectionConstraint")
                        .is_none_or(|constraint| {
                            self.target_selection_satisfies_constraint(
                                selection,
                                constraint,
                                &assignment,
                            )
                        })
                }) {
                    let mut expanded = assignment.clone();
                    expanded.decisions.insert(
                        id.clone(),
                        Value::Array(
                            selection
                                .iter()
                                .map(|target| serde_json::to_value(target).unwrap_or(Value::Null))
                                .collect(),
                        ),
                    );
                    for (target_index, target) in selection.into_iter().enumerate() {
                        let target_id = if count == 1 {
                            id.clone()
                        } else {
                            format!("{id}:{target_index}")
                        };
                        expanded.targets.insert(target_id.clone(), target);
                        if is_target_choice {
                            expanded.target_order.push(target_id);
                        }
                    }
                    next.push(expanded);
                    if next.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if next.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            if next.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }
        Ok(next)
    }

    /// Expands each declaration by every division of a quantity among its chosen targets.
    fn divide_quantity_declarations<E>(
        &self,
        controller_id: &str,
        decision: &Value,
        id: &String,
        assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        let target_decision_id = decision["targetsDecisionId"]
            .as_str()
            .ok_or(Failure::GrammarRejected)?;
        let minimum =
            integer_value(&decision["minimumPerTarget"]).ok_or(Failure::GrammarRejected)?;
        let mut next = Vec::new();
        let mut undivided = Vec::new();
        for assignment in assignments {
            let target_count = assignment
                .decisions
                .get(target_decision_id)
                .ok_or(Failure::GrammarRejected)?
                .as_array()
                .ok_or(Failure::GrammarRejected)?
                .len();
            // CR 601.2c-d: an optional slot (`up to two`, `any number of`)
            // may be declared empty; nothing is then divided. These
            // declarations follow every one that has a target.
            if target_count == 0 {
                let mut expanded = assignment;
                expanded
                    .decisions
                    .insert(id.clone(), Value::Array(Vec::new()));
                undivided.push(expanded);
                continue;
            }
            let quantity = self
                .numeric_expression_with_source_and_decisions(
                    &decision["quantity"],
                    controller_id,
                    None,
                    &assignment.decisions,
                )
                .ok_or(Failure::GrammarRejected)?;
            for division in positive_integer_compositions(
                quantity,
                target_count,
                minimum,
                MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
            ) {
                let mut expanded = assignment.clone();
                expanded.decisions.insert(
                    id.clone(),
                    Value::Array(division.into_iter().map(Value::from).collect()),
                );
                next.push(expanded);
            }
            if next.len() >= MAX_DECLARATION_OPTIONS {
                break;
            }
        }
        next.extend(undivided);
        next.truncate(MAX_DECLARATION_OPTIONS);
        Ok(next)
    }

    /// Expands declarations by the decisions of each spell ability, in order.
    pub(super) fn expand_spell_ability_declarations<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
        staging: Option<TargetStaging<'_>>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            if !declaration_shape_supported(rule) {
                return Err(Failure::GrammarRejected);
            }
            for decision in rule["declaration"]["decisions"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let id = decision["id"]
                    .as_str()
                    .ok_or(Failure::GrammarRejected)?
                    .to_string();
                match value_kind(decision) {
                    Some("chooseNumber") => {
                        assignments = self.choose_number_declarations(
                            card,
                            controller_id,
                            decision,
                            &id,
                            assignments,
                            resolve_budget,
                        )?;
                    }
                    Some("chooseModes") => {
                        assignments = self.choose_modes_declarations(
                            card,
                            controller_id,
                            decision,
                            &id,
                            assignments,
                        )?;
                    }
                    Some("chooseOption") => {
                        assignments = self.choose_option_declarations(
                            controller_id,
                            decision,
                            &id,
                            assignments,
                        )?;
                    }
                    Some("chooseTargets" | "chooseObjects") => {
                        assignments = self.choose_targets_declarations(
                            card,
                            controller_id,
                            rule,
                            decision,
                            &id,
                            assignments,
                            staging,
                        )?;
                    }
                    Some("divideQuantityAmongTargets") => {
                        assignments = self.divide_quantity_declarations(
                            controller_id,
                            decision,
                            &id,
                            assignments,
                        )?;
                    }
                    _ => return Err(Failure::GrammarRejected),
                }
            }
        }
        Ok(assignments)
    }
}

/// The selections whose modes' weights (`optionWeights`, one per option)
/// total at most `maximumWeight` (CR 700.2i); every selection when the
/// decision weighs no option. `None` for a malformed weighting.
fn within_mode_weight_budget(decision: &Value, selections: Vec<Value>) -> Option<Vec<Value>> {
    let Some(weights) = decision.get("optionWeights") else {
        return Some(selections);
    };
    let options = decision["options"].as_array()?;
    let weights = weights
        .as_array()?
        .iter()
        .map(|weight| weight.as_u64().filter(|weight| *weight >= 1))
        .collect::<Option<Vec<_>>>()?;
    let budget = decision["maximumWeight"]
        .as_u64()
        .filter(|budget| *budget >= 1)?;
    if weights.len() != options.len() {
        return None;
    }
    let weight_of = |mode: &Value| {
        options
            .iter()
            .position(|option| option == mode)
            .map(|index| weights[index])
    };
    let mut kept = Vec::new();
    for selection in selections {
        let total = selection
            .as_array()?
            .iter()
            .map(weight_of)
            .try_fold(0_u64, |total, weight| total.checked_add(weight?))?;
        if total <= budget {
            kept.push(selection);
        }
    }
    Some(kept)
}

fn mode_selections(
    options: &[Value],
    minimum: usize,
    maximum: usize,
    allow_repeated: bool,
) -> Vec<Value> {
    fn choose(
        options: &[Value],
        start: usize,
        remaining: usize,
        allow_repeated: bool,
        selected: &mut Vec<Value>,
        selections: &mut Vec<Value>,
    ) {
        if remaining == 0 {
            selections.push(Value::Array(selected.clone()));
            return;
        }
        for index in start..options.len() {
            selected.push(options[index].clone());
            choose(
                options,
                if allow_repeated { index } else { index + 1 },
                remaining - 1,
                allow_repeated,
                selected,
                selections,
            );
            selected.pop();
            if selections.len() >= MAX_DECLARATION_OPTIONS {
                return;
            }
        }
    }

    let mut selections = Vec::new();
    let maximum = if allow_repeated {
        maximum
    } else {
        maximum.min(options.len())
    };
    for count in minimum..=maximum {
        choose(
            options,
            0,
            count,
            allow_repeated,
            &mut Vec::new(),
            &mut selections,
        );
        if selections.len() >= MAX_DECLARATION_OPTIONS {
            break;
        }
    }
    selections
}

fn positive_integer_compositions(
    total: i32,
    parts: usize,
    minimum: i32,
    maximum: usize,
) -> Vec<Vec<i32>> {
    fn build(
        remaining: i32,
        parts_left: usize,
        minimum: i32,
        current: &mut Vec<i32>,
        results: &mut Vec<Vec<i32>>,
        maximum: usize,
    ) {
        if results.len() >= maximum {
            return;
        }
        if parts_left == 1 {
            if remaining >= minimum {
                current.push(remaining);
                results.push(current.clone());
                current.pop();
            }
            return;
        }
        let reserved = minimum.saturating_mul(parts_left.saturating_sub(1) as i32);
        for value in minimum..=remaining.saturating_sub(reserved) {
            current.push(value);
            build(
                remaining - value,
                parts_left - 1,
                minimum,
                current,
                results,
                maximum,
            );
            current.pop();
            if results.len() >= maximum {
                return;
            }
        }
    }

    if parts == 0 || minimum < 1 || total < minimum.saturating_mul(parts as i32) {
        return Vec::new();
    }
    let mut results = Vec::new();
    build(
        total,
        parts,
        minimum,
        &mut Vec::new(),
        &mut results,
        maximum,
    );
    results
}
