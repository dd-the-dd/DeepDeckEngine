//! `N mana in any combination of ...` (CR 106.1b): the player says how much
//! of each type. A few units are listed whole; beyond, the number of each
//! type is asked in turn, so any combination can be answered and each answer
//! is checked against what is left.
use super::*;

/// The most combinations a decision lists: every one of five units of five
/// colors.
pub(super) const MOST_LISTED: usize = 126;

/// What a mana ability's action says when the combination is asked as it is
/// activated: the types to share the mana between.
const DISTRIBUTION: &str = "manaDistribution";

const COLORS: [&str; 5] = ["W", "U", "B", "R", "G"];

/// The number of multisets of `amount` units of `kinds` types, `None` beyond
/// `most`.
fn combinations(kinds: usize, amount: usize, most: usize) -> Option<usize> {
    let mut count = 1_usize;
    for step in 1..kinds {
        count = count.checked_mul(amount.checked_add(step)?)? / step;
        if count > most {
            return None;
        }
    }
    Some(count)
}

/// The combinations of `amount` units of `types`, `most` at most. When there
/// are more, those that repeat a combination of fewer units: what an
/// automatic payment looks through for the colors of a cost.
pub(super) fn listed_combinations(types: &[&str], amount: usize, most: usize) -> Vec<Vec<String>> {
    if types.is_empty() {
        return Vec::new();
    }
    if combinations(types.len(), amount, most).is_some() {
        return mana_production::type_multisets(types, amount);
    }
    let units = (1..amount)
        .take_while(|units| combinations(types.len(), *units, most).is_some())
        .last()
        .unwrap_or(1);
    let rank = |symbol: &String| types.iter().position(|kind| kind == symbol);
    let mut seen = BTreeSet::new();
    mana_production::type_multisets(types, units)
        .into_iter()
        .map(|mut few| {
            let copies = few.iter().fold(BTreeMap::new(), |mut copies, symbol| {
                *copies.entry(symbol.clone()).or_insert(0_usize) += 1;
                copies
            });
            few.sort_by_key(|symbol| (std::cmp::Reverse(copies[symbol]), rank(symbol)));
            let mut all = few.into_iter().cycle().take(amount).collect::<Vec<_>>();
            all.sort_by_key(rank);
            all
        })
        .filter(|all| seen.insert(all.clone()))
        .collect()
}

/// `N mana in any combination of colors`.
pub(super) fn color_combinations(amount: usize) -> Vec<Vec<String>> {
    listed_combinations(&COLORS, amount, MOST_LISTED)
}

/// One group of a production (see `mana_production::CHOOSE_MANA_GROUPS`).
struct Group {
    amount: usize,
    types: Vec<String>,
    distribution: String,
}

/// The groups of `value`, their amounts read by `scalar`; `None` for another
/// kind of production or an amount that cannot be read.
fn groups_of(value: &Value, scalar: &dyn Fn(&Value) -> Option<i32>) -> Option<Vec<Group>> {
    let amount = |expression: &Value| {
        integer_value(expression)
            .or_else(|| scalar(expression))
            .and_then(|amount| usize::try_from(amount.max(0)).ok())
    };
    match value_kind(value) {
        Some("chooseColors") => Some(vec![Group {
            amount: amount(&value["amount"])?,
            types: COLORS.map(ToOwned::to_owned).to_vec(),
            distribution: "anyCombination".to_string(),
        }]),
        Some(mana_production::CHOOSE_MANA_GROUPS) => value["groups"]
            .as_array()?
            .iter()
            .map(|group| {
                Some(Group {
                    amount: amount(&group["amount"])?,
                    types: group["types"]
                        .as_array()?
                        .iter()
                        .map(|symbol| symbol.as_str().map(ToOwned::to_owned))
                        .collect::<Option<Vec<_>>>()?,
                    distribution: group["distribution"].as_str()?.to_string(),
                })
            })
            .collect(),
        _ => None,
    }
}

<<<<<<< HEAD
/// How many of the units an action makes its triggers add (`manaTriggered`).
fn triggered_units(action: &LegalAction) -> usize {
    action
        .decisions
        .get("manaTriggered")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

=======
>>>>>>> origin/main
impl GameEngine {
    /// The mana of a resolving effect whose combinations are too many to list,
    /// asked group by group; `None` when they are few.
    pub(super) fn ask_mana_groups(
        &self,
        value: &Value,
        player_id: &str,
        stack_object: &StackObject,
        scalar: &dyn Fn(&Value) -> Option<i32>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<Vec<String>>, EngineError> {
        let Some(groups) = groups_of(value, scalar) else {
            return Ok(None);
        };
        let count = |group: &Group| match group.distribution.as_str() {
            "anyCombination" => combinations(group.types.len(), group.amount, MOST_LISTED),
            "oneType" => Some(group.types.len()),
            // At most twenty: three of six types.
            "pairwiseDifferent" => Some(20),
            _ => Some(0),
        };
        let all = groups.iter().try_fold(1_usize, |all, group| {
            all.checked_mul(count(group)?)
                .filter(|all| *all <= MOST_LISTED)
        });
        if all.is_some() {
            return Ok(None);
        }
        let distinct = value["distinctGroupTypes"].as_bool() == Some(true);
        let mut one_types = Vec::<String>::new();
        let mut made = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            if group.amount == 0 {
                continue;
            }
            let id = format!("resolution:{}:mana:{index}", stack_object.id);
            if group.distribution == "anyCombination" {
                made.extend(self.ask_mana_combination(
                    &group.types,
                    group.amount,
                    player_id,
                    &stack_object.card.instance_id,
                    &id,
                    provider,
                )?);
                continue;
            }
            let mut group = json!({
                "amount": group.amount,
                "types": group.types,
                "distribution": group.distribution,
            });
            if distinct && let Some(types) = group["types"].as_array_mut() {
                types.retain(|symbol| {
                    symbol
                        .as_str()
                        .is_some_and(|symbol| !one_types.iter().any(|taken| taken == symbol))
                });
            }
            let options =
                mana_production::mana_group_options(&json!({ "groups": [group.clone()] }))
                    .filter(|options| !options.is_empty())
                    .ok_or_else(|| {
                        EngineError::new("a group of a mana production has no legal types")
                    })?;
            let chosen = self.choose_mana_output(id, player_id, stack_object, options, provider)?;
            if group["distribution"] == "oneType" {
                one_types.extend(chosen.first().cloned());
            }
            made.extend(chosen);
        }
        Ok(Some(made))
    }

    /// Asks how many of the `amount` units have each of `types`: the last
    /// type takes what is left.
    pub(super) fn ask_mana_combination(
        &self,
        types: &[String],
        amount: usize,
        player_id: &str,
        source_id: &str,
        request_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<String>, EngineError> {
        let mut made = Vec::<String>::new();
        for (index, symbol) in types.iter().enumerate() {
            let left = amount - made.len();
            if left == 0 {
                break;
            }
            let count = if index + 1 == types.len() {
                left
            } else {
                let most = i32::try_from(left)
                    .map_err(|_| EngineError::new("a mana production is out of range"))?;
                let chosen = self.choose_number_about(
                    provider,
                    format!("{request_id}:{symbol}"),
                    player_id.to_string(),
                    format!("{DISTRIBUTION}:{symbol}"),
                    0,
                    most,
                    format!("How many {{{symbol}}} of the {left} mana left to share"),
                    Some(source_id.to_string()),
                    BTreeMap::from([(
                        DISTRIBUTION.to_string(),
                        json!({
                            "amount": left,
                            "types": types[index..],
                            "chosen": made,
                        }),
                    )]),
                )?;
                usize::try_from(chosen)
                    .map_err(|_| EngineError::new("a mana share cannot be negative"))?
            };
            made.extend(std::iter::repeat_n(symbol.clone(), count));
        }
        Ok(made)
    }

    /// The types a mana ability shares its units between, when its action
    /// lists only some of the combinations.
    fn unlisted_combination(
        &self,
        action: &LegalAction,
    ) -> Result<Option<Vec<String>>, EngineError> {
        let Some(source) = action
            .card_instance_id
            .as_deref()
            .and_then(|id| self.permanent_position(id))
            .map(|(player, card)| &self.state.players[player].battlefield[card])
        else {
            return Ok(None);
        };
        let made = action.decisions["manaProduced"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
<<<<<<< HEAD
        // The mana its triggers add is not the ability's to share.
        let made = &made[..made.len().saturating_sub(triggered_units(action))];
=======
>>>>>>> origin/main
        let units = made.len();
        if units <= 5 {
            return Ok(None);
        }
        let origin = granted_mana_program::declared_origin(action)?;
        let Some(rule) = self.resolve_mana_program(source, origin.as_ref())? else {
            return Ok(None);
        };
        let scalar = |expression: &Value| {
            self.numeric_expression_with_source(expression, &action.player_id, Some(source))
        };
        let Some(groups) = groups_of(&rule["effects"][0]["mana"], &scalar) else {
            return Ok(None);
        };
        // A production another effect multiplies or replaces is not shared unit by unit.
        Ok(match groups.as_slice() {
            [group]
                if group.distribution == "anyCombination"
                    && group.amount == units
                    && made
                        .iter()
                        .all(|symbol| group.types.iter().any(|kind| symbol == kind.as_str()))
                    && combinations(group.types.len(), units, MOST_LISTED).is_none() =>
            {
                Some(group.types.clone())
            }
            _ => None,
        })
    }

    /// `actions` with, for a mana ability of too many combinations, one action
    /// that asks for the combination as it is activated.
    pub(super) fn with_asked_combinations(
        &self,
        actions: Vec<LegalAction>,
    ) -> Result<Vec<LegalAction>, EngineError> {
        let mut asked = BTreeSet::new();
        let mut kept = Vec::new();
        for mut action in actions {
            if !action.decisions.contains_key(DISTRIBUTION) {
                let Some(types) = self.unlisted_combination(&action)? else {
                    kept.push(action);
                    continue;
                };
                let listed = action.decisions["manaProduced"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|symbol| format!("{{{symbol}}}"))
                    .collect::<Vec<_>>();
<<<<<<< HEAD
                let listed = &listed[..listed.len().saturating_sub(triggered_units(&action))];
=======
>>>>>>> origin/main
                let any = types
                    .iter()
                    .map(|symbol| format!("{{{symbol}}}"))
                    .collect::<Vec<_>>()
                    .join("/");
                action.label = action.label.replace(
                    &listed.concat(),
                    &format!("{} mana in any combination of {any}", listed.len()),
                );
                action
                    .decisions
                    .insert(DISTRIBUTION.to_string(), json!({ "types": types }));
            }
            let mut same = action.clone();
            same.id.clear();
            same.label.clear();
            for output in ["manaProduced", "manaDeclaredOutput", DISTRIBUTION] {
                same.decisions.remove(output);
            }
            let same = serde_json::to_string(&same)
                .map_err(|error| EngineError::new(error.to_string()))?;
            if asked.insert(same) {
                kept.push(action);
            }
        }
        Ok(kept)
    }

    /// The mana of an activation, its combination asked when the action says
    /// so.
    pub(super) fn asked_activation_mana(
        &self,
        action: &LegalAction,
        source: &CardInstance,
        symbols: Vec<String>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<String>, EngineError> {
        let Some(asked) = action.decisions.get(DISTRIBUTION) else {
            return Ok(symbols);
        };
        let types = asked["types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if types.is_empty() || symbols.iter().any(|symbol| !types.contains(symbol)) {
            return Err(EngineError::new(
                "the mana combination asked is not one of its ability",
            ));
        }
        self.ask_mana_combination(
            &types,
            symbols.len(),
            &action.player_id,
            &source.instance_id,
            &format!("mana-ability:{}", source.instance_id),
            provider,
        )
    }
}
