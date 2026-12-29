//! Casting-cost selection shared by declaration legality and mana payment.
//!
//! The selected, unresolved mana cost is kept separate from payment so rules
//! that constrain the declared value of X can inspect whether the chosen cost
//! actually contains X before symbols are substituted.

use super::*;

/// The base cost a casting declaration selects (CR 601.2b, 118.9). Spell
/// extras (kicker, splice, replicate, floors) are deliberately outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CastingBase {
    Printed,
    Waived,
    Awaken,
    Foretell,
    Impending,
    Bestow,
    Escape,
    Mayhem,
    Flashback,
    Miracle,
    Room(usize),
}

/// A step the cast records on the spell once it is on the stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CastingFollowUp {
    /// "If its alternative cost was paid" checks read
    /// `castWithAlternativeCost:<mode>`.
    MarkAlternativeCost(String),
    /// CR 702.33d-e: the kick record of a kicked spell (how many times its
    /// kicker costs were paid, and which ones), kept by the permanent it
    /// becomes.
    Kicked(KickRecord),
    /// CR 702.157a: how many times the repeatable additional cost was paid
    /// (`its squad cost was paid`), kept by the permanent it becomes.
    AdditionalCostRepeated(usize),
}

/// The decision counting the payments of a repeatable kicker cost
/// (multikicker, CR 702.33c).
pub(super) const KICK_COUNT_DECISION: &str = "kickCount";
/// The permanent flag of one paid kicker cost (`kickerPaid:{R}`), the same
/// key as the cast decision that paid it.
const KICKER_PAID_PREFIX: &str = "kickerPaid:";
/// Threshold flags of the kick count: `kickCount:N` for every N up to the
/// number of times the spell was kicked (CR 702.33e).
const KICK_COUNT_FLAG_PREFIX: &str = "kickCount:";

/// How many times a spell's kicker costs were paid, and which costs
/// (CR 702.33d-e). A multikicker counts each repetition; a card with two
/// kicker costs counts each paid one (`kicked twice`, CR 702.33f).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct KickRecord {
    pub count: usize,
    /// The keys of the paid kicker costs (`{R}`), in decision order.
    pub costs: Vec<String>,
}

impl KickRecord {
    /// The record a casting declaration states: `kickCount` repetitions of a
    /// multikicker, else one payment for `kicked` plus one per paid cost of
    /// a card with several kicker costs.
    pub(super) fn of(decisions: &BTreeMap<String, Value>) -> Self {
        let costs = decisions
            .iter()
            .filter(|(id, paid)| id.starts_with(KICKER_PAID_PREFIX) && paid.as_bool() == Some(true))
            .map(|(id, _)| id[KICKER_PAID_PREFIX.len()..].to_string())
            .collect::<Vec<_>>();
        let count = match decisions.get(KICK_COUNT_DECISION).and_then(Value::as_u64) {
            Some(times) => usize::try_from(times).unwrap_or(usize::MAX),
            None => {
                usize::from(decisions.get("kicked").and_then(Value::as_bool) == Some(true))
                    + costs.len()
            }
        };
        Self { count, costs }
    }

    /// The flags the permanent keeps: `kicked`, the kick-count thresholds
    /// and each paid cost. An unkicked spell records nothing.
    pub(super) fn flags(&self) -> Vec<String> {
        if self.count == 0 {
            return Vec::new();
        }
        std::iter::once("kicked".to_string())
            .chain((1..=self.count).map(|times| format!("{KICK_COUNT_FLAG_PREFIX}{times}")))
            .chain(
                self.costs
                    .iter()
                    .map(|cost| format!("{KICKER_PAID_PREFIX}{cost}")),
            )
            .collect()
    }

    /// The kick count a permanent's flags record (zero for a permanent that
    /// was not kicked or not cast).
    pub(super) fn count_from_flags(flags: &BTreeMap<String, bool>) -> usize {
        let mut count = 0_usize;
        while flags
            .get(&format!("{KICK_COUNT_FLAG_PREFIX}{}", count + 1))
            .copied()
            .unwrap_or(false)
        {
            count += 1;
        }
        // A kicked permanent without thresholds still reads once.
        count.max(usize::from(flags.get("kicked").copied().unwrap_or(false)))
    }
}

/// `kickCount {spell: self, cost?}` (`for each time it was kicked`, `the
/// number of times this spell was kicked`, CR 702.33e); with `cost`, whether
/// that one kicker cost was paid (`kicked with its {R} kicker`, 0 or 1).
pub(super) fn kick_count_supported(expression: &Value) -> bool {
    value_kind(&expression["spell"]) == Some("self")
        && expression.get("cost").is_none_or(Value::is_string)
}

/// The kick count of the ability's own source: its cast decisions while it
/// is the spell being resolved, else the record its permanent keeps.
pub(super) fn kick_count(
    expression: &Value,
    source: Option<&CardInstance>,
    cast_decisions: Option<&BTreeMap<String, Value>>,
) -> i32 {
    if let Some(cost) = expression["cost"].as_str() {
        let empty = BTreeMap::new();
        return i32::from(kicker_cost_paid(
            cost,
            source,
            cast_decisions.unwrap_or(&empty),
        ));
    }
    let recorded = source.map_or(0, |card| KickRecord::count_from_flags(&card.flags));
    let count = match cast_decisions {
        Some(decisions) => KickRecord::of(decisions).count.max(recorded),
        None => recorded,
    };
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// The decision counting the payments of a repeatable additional cost
/// (`you may pay {2} any number of times`, squad, CR 702.157a).
pub(super) const ADDITIONAL_COST_REPETITIONS_DECISION: &str = "additionalCostRepetitions";
/// Threshold flags of that count on the permanent the spell became.
const ADDITIONAL_COST_PAID_FLAG_PREFIX: &str = "additionalCostPaid:";

fn additional_cost_repetitions(decisions: &BTreeMap<String, Value>) -> usize {
    decisions
        .get(ADDITIONAL_COST_REPETITIONS_DECISION)
        .and_then(Value::as_u64)
        .and_then(|times| usize::try_from(times).ok())
        .unwrap_or(0)
}

fn additional_cost_repetitions_from_flags(flags: &BTreeMap<String, bool>) -> usize {
    let mut count = 0_usize;
    while flags
        .get(&format!("{ADDITIONAL_COST_PAID_FLAG_PREFIX}{}", count + 1))
        .copied()
        .unwrap_or(false)
    {
        count += 1;
    }
    count
}

/// `additionalCostPaymentCount {spell: self}` (`for each time its squad
/// cost was paid`, CR 702.157a).
pub(super) fn additional_cost_payment_count_supported(expression: &Value) -> bool {
    value_kind(&expression["spell"]) == Some("self")
}

/// The payments of the source's repeatable additional cost: its cast
/// decisions while it is the spell being resolved, else its permanent's
/// record.
pub(super) fn additional_cost_payment_count(
    source: Option<&CardInstance>,
    cast_decisions: Option<&BTreeMap<String, Value>>,
) -> i32 {
    let recorded = source.map_or(0, |card| {
        additional_cost_repetitions_from_flags(&card.flags)
    });
    let count = cast_decisions
        .map_or(0, additional_cost_repetitions)
        .max(recorded);
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// `repeat {times, costs}`: how many times a repeatable additional cost's
/// payments are made for one declaration (CR 601.2f, 702.157a).
pub(super) fn repeated_cost_times(cost: &Value, decisions: &BTreeMap<String, Value>) -> usize {
    match value_kind(&cost["times"]) {
        Some("decisionResult") => cost["times"]["decisionId"]
            .as_str()
            .and_then(|id| decisions.get(id))
            .and_then(Value::as_u64)
            .and_then(|times| usize::try_from(times).ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// A repeated additional cost repeats mana payments only, counted by one
/// declared number.
pub(super) fn repeated_cost_supported(cost: &Value) -> bool {
    value_kind(&cost["times"]) == Some("decisionResult")
        && cost["times"]["decisionId"].as_str() == Some(ADDITIONAL_COST_REPETITIONS_DECISION)
        && cost["costs"].as_array().is_some_and(|costs| {
            !costs.is_empty()
                && costs.iter().all(|cost| {
                    value_kind(cost) == Some("payMana")
                        && cost["manaCost"].as_str().is_some_and(|mana| {
                            parse_fixed_mana_requirement_checked(mana).is_some()
                        })
                })
        })
}

/// Whether one kicker cost was paid for the source (`kicked with its {R}
/// kicker`, CR 702.33f): the spell's cast decision, or the flag its
/// permanent keeps.
pub(super) fn kicker_cost_paid(
    cost: &str,
    source: Option<&CardInstance>,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    let key = format!("{KICKER_PAID_PREFIX}{cost}");
    decisions.get(&key).and_then(Value::as_bool) == Some(true)
        || source.is_some_and(|card| card.flags.get(&key).copied().unwrap_or(false))
}

/// Whether the source was kicked (CR 702.33d): its cast decisions or the
/// flag its permanent keeps.
pub(super) fn was_kicked(
    source: Option<&CardInstance>,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    KickRecord::of(decisions).count > 0
        || source.is_some_and(|card| KickRecord::count_from_flags(&card.flags) > 0)
}

/// The mana a kicker ability adds to the total cost for one declaration
/// (CR 702.33a-c, 601.2f): each paid cost of a card with several kicker
/// costs, the one cost of a kicked spell, or a multikicker's cost once per
/// declared repetition.
pub(super) fn kicker_mana_costs(
    ability: &Value,
    decisions: &BTreeMap<String, Value>,
) -> Vec<String> {
    if ability["repeatable"].as_bool() == Some(true) {
        let times = decisions
            .get(KICK_COUNT_DECISION)
            .and_then(Value::as_u64)
            .and_then(|times| usize::try_from(times).ok())
            .unwrap_or(0);
        return ability["cost"]["manaCost"]
            .as_str()
            .map(|cost| std::iter::repeat_n(cost.to_string(), times).collect())
            .unwrap_or_default();
    }
    let multiple = ability["costs"].is_array();
    kicker_costs(ability)
        .into_iter()
        .filter(|cost| {
            if multiple {
                kicker_cost_decision_id(cost).is_some_and(|decision_id| {
                    decisions.get(&decision_id).and_then(Value::as_bool) == Some(true)
                })
            } else {
                decisions.get("kicked").and_then(Value::as_bool) == Some(true)
            }
        })
        .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned))
        .collect()
}

/// The declarations of a multikicker (CR 702.33c): each assignment is
/// expanded with every number of repetitions the caster's mana budget can
/// pay, zero included. `kicked` marks a declaration with at least one.
pub(super) fn multikicker_declarations(
    assignments: Vec<CastingDeclaration>,
    ability: &Value,
    budget: usize,
) -> Vec<CastingDeclaration> {
    let per_payment = ability["cost"]["manaCost"]
        .as_str()
        .map(mana_cost_mana_amount)
        .and_then(|amount| usize::try_from(amount).ok())
        .unwrap_or(0)
        .max(1);
    let maximum = (budget / per_payment).min(MAX_DECLARATION_OPTIONS.saturating_sub(1));
    let mut expanded = Vec::new();
    for assignment in assignments {
        for times in 0..=maximum {
            let mut declaration = assignment.clone();
            declaration
                .decisions
                .insert(KICK_COUNT_DECISION.to_string(), Value::from(times));
            declaration
                .decisions
                .insert("kicked".to_string(), Value::Bool(times > 0));
            expanded.push(declaration);
            if expanded.len() >= MAX_DECLARATION_OPTIONS {
                return expanded;
            }
        }
    }
    expanded
}

/// The casting mode one declaration selected, as data:
/// `castingMode{fromZone, base, additionalCosts, followUps}`. Cost and
/// stack-time readers classify a declaration through this value instead of
/// re-reading individual decision flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CastingMode {
    pub from_zone: String,
    pub base: CastingBase,
    /// Mana components the mode adds to its selected base.
    pub additional_costs: Vec<String>,
    pub follow_ups: Vec<CastingFollowUp>,
}

impl CastingMode {
    pub(super) fn of(decisions: &BTreeMap<String, Value>) -> Self {
        let chosen = |key: &str| decisions.get(key).and_then(Value::as_bool) == Some(true);
        let base = if chosen("useAlternativePlayerCounterCost")
            || chosen("useSacrificeAlternativeCost")
            || chosen("useAlternativeCost")
            || chosen("withoutPayingManaCost")
        {
            CastingBase::Waived
        } else if chosen("awakened") {
            CastingBase::Awaken
        } else if chosen("useForetell") {
            CastingBase::Foretell
        } else if chosen("useImpending") {
            CastingBase::Impending
        } else if chosen("useBestow")
            && decisions
                .get("bestowManaCost")
                .and_then(Value::as_str)
                .is_some()
        {
            CastingBase::Bestow
        } else if chosen("useEscape") {
            CastingBase::Escape
        } else if chosen("useMayhem") {
            CastingBase::Mayhem
        } else if chosen("useFlashback") {
            CastingBase::Flashback
        } else if chosen("miracleCast") {
            CastingBase::Miracle
        } else if let Some(index) = decisions
            .get("roomDoor")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
        {
            CastingBase::Room(index)
        } else {
            CastingBase::Printed
        };
        let mut follow_ups = Vec::new();
        if chosen("useAlternativeCost")
            && let Some(mode) = decisions.get("alternativeCostMode").and_then(Value::as_str)
        {
            follow_ups.push(CastingFollowUp::MarkAlternativeCost(mode.to_string()));
        }
        let kick = KickRecord::of(decisions);
        if kick.count > 0 {
            follow_ups.push(CastingFollowUp::Kicked(kick));
        }
        let repetitions = additional_cost_repetitions(decisions);
        if repetitions > 0 {
            follow_ups.push(CastingFollowUp::AdditionalCostRepeated(repetitions));
        }
        Self {
            from_zone: decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                .unwrap_or("hand")
                .to_string(),
            base,
            additional_costs: Vec::new(),
            follow_ups,
        }
    }

    /// Whether the printed (or Room door) mana cost is the base, so a
    /// conditional alternative or a permission's mana route may replace it.
    pub(super) fn uses_ordinary_base(&self) -> bool {
        matches!(self.base, CastingBase::Printed | CastingBase::Room(_))
    }

    /// Flags the spell carries on the stack for later "if it was" checks.
    pub(super) fn follow_up_flags(&self) -> impl Iterator<Item = String> + '_ {
        self.follow_ups
            .iter()
            .flat_map(|follow_up| match follow_up {
                CastingFollowUp::MarkAlternativeCost(mode) => {
                    vec![format!("castWithAlternativeCost:{mode}")]
                }
                CastingFollowUp::Kicked(record) => record.flags(),
                CastingFollowUp::AdditionalCostRepeated(times) => (1..=*times)
                    .map(|paid| format!("{ADDITIONAL_COST_PAID_FLAG_PREFIX}{paid}"))
                    .collect(),
            })
    }
}

/// Whether this declaration would pay the printed mana cost of a card that has
/// none: such a cost cannot be paid (CR 118.6, 202.1b), so the card is cast
/// only by an alternative cost or without paying its mana cost. A cost of zero
/// is printed `{0}`.
pub(super) fn lacks_a_payable_mana_cost(
    card: &CardDefinition,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    card.mana_cost.trim().is_empty()
        && CastingMode::of(decisions).base == CastingBase::Printed
        && !decisions.contains_key("alternativeManaCost")
}

fn remove_generic_mana_from_components(costs: &mut [String], amount: i32) {
    let mut remaining = amount.max(0);
    for cost in costs {
        if remaining == 0 {
            break;
        }
        let removable = mana_cost_generic_amount(cost);
        *cost = reduce_generic_mana_cost(cost, remaining);
        remaining = remaining.saturating_sub(removable);
    }
}

/// One colored reduction of a spell's total cost (CR 118.7b-c): `amount`
/// mana of `symbol` (`W`, `U`, `B`, `R`, `G` or `C`). The part exceeding the
/// cost's component of that type reduces its generic component unless the
/// rule says it reduces only colored mana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ColoredCastingReduction {
    pub symbol: String,
    pub amount: i32,
    pub excess_reduces_generic: bool,
}

const COLORED_REDUCTION_SYMBOLS: [&str; 6] = ["W", "U", "B", "R", "G", "C"];

/// Shape of a reduction modifier's `coloredMana` field: the symbols of one
/// delta, how many times it applies, and the excess policy.
/// `castOrdinal`: a later spell of the caster's turn (the first one is
/// `firstEachTurn`), CR 601.2i.
pub(super) fn cast_ordinal_supported(ordinal: &Value) -> bool {
    ordinal
        .as_u64()
        .is_some_and(|ordinal| (2..=10).contains(&ordinal))
}

pub(super) fn colored_reduction_supported(reduction: &Value) -> bool {
    reduction.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| matches!(key.as_str(), "symbols" | "times" | "excessReducesGeneric"))
    }) && reduction["symbols"].as_array().is_some_and(|symbols| {
        !symbols.is_empty()
            && symbols.iter().all(|symbol| {
                symbol
                    .as_str()
                    .is_some_and(|symbol| COLORED_REDUCTION_SYMBOLS.contains(&symbol))
            })
    }) && numeric_expression_supported(&reduction["times"])
        && reduction["excessReducesGeneric"].is_boolean()
}

/// The colored reductions one `coloredMana` field gives when its delta
/// applies `times` times.
pub(super) fn colored_casting_reductions(
    reduction: &Value,
    times: i32,
) -> Result<Vec<ColoredCastingReduction>, EngineError> {
    if !colored_reduction_supported(reduction) {
        return Err(EngineError::new("unsupported colored casting reduction"));
    }
    let times = times.max(0);
    let excess_reduces_generic = reduction["excessReducesGeneric"].as_bool() == Some(true);
    let mut counts = BTreeMap::<String, i32>::new();
    for symbol in reduction["symbols"].as_array().into_iter().flatten() {
        let symbol = symbol.as_str().unwrap_or_default().to_string();
        let count = counts.entry(symbol).or_default();
        *count = count
            .checked_add(times)
            .ok_or_else(|| EngineError::new("colored casting reduction exceeds i32"))?;
    }
    Ok(counts
        .into_iter()
        .filter(|(_, amount)| *amount > 0)
        .map(|(symbol, amount)| ColoredCastingReduction {
            symbol,
            amount,
            excess_reduces_generic,
        })
        .collect())
}

/// Removes each colored reduction from the cost components (CR 118.7b-c)
/// and returns the generic reduction its excess adds. A component symbol
/// that is hybrid or Phyrexian in the reduced color has no rule here and is
/// refused rather than guessed.
fn apply_colored_casting_reductions(
    costs: &mut [String],
    reductions: &[ColoredCastingReduction],
) -> Result<i32, EngineError> {
    let mut excess = 0_i32;
    for reduction in reductions {
        let mut remaining = reduction.amount;
        for cost in costs.iter_mut() {
            if remaining == 0 {
                break;
            }
            let mut symbols = parse_mana_symbols(cost);
            if symbols.iter().any(|symbol| {
                symbol.contains('/') && symbol.split('/').any(|part| part == reduction.symbol)
            }) {
                return Err(EngineError::new(
                    "a colored cost reduction of a hybrid or Phyrexian symbol is unsupported",
                ));
            }
            let before = symbols.len();
            symbols.retain(|symbol| {
                if remaining > 0 && *symbol == reduction.symbol {
                    remaining -= 1;
                    false
                } else {
                    true
                }
            });
            if symbols.len() != before {
                *cost = symbols
                    .iter()
                    .map(|symbol| format!("{{{symbol}}}"))
                    .collect::<String>();
            }
        }
        if reduction.excess_reduces_generic {
            excess = excess
                .checked_add(remaining)
                .ok_or_else(|| EngineError::new("casting reduction total exceeds i32"))?;
        }
    }
    Ok(excess)
}

/// `This spell costs COST more to cast for each target beyond the first`
/// (CR 601.2f; strive, CR 702.108): a fixed mana increase of the spell's own
/// total cost, counted on the targets chosen before that cost (CR 601.2c).
pub(super) fn own_casting_increase_supported(modifier: &Value) -> bool {
    value_kind(modifier) == Some("increaseOwnCastingCost")
        && modifier.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| matches!(key.as_str(), "kind" | "manaCost" | "per"))
        })
        && modifier["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_fixed_mana_requirement_checked(cost).is_some())
        && modifier["per"].as_str() == Some("targetBeyondFirst")
}

/// The increases a spell's own `increaseOwnCastingCost` rules add for the
/// targets of one casting declaration: one copy of the cost for each chosen
/// target after the first.
pub(super) fn own_target_count_increases(
    card: &CardDefinition,
    targets: &BTreeMap<String, TargetRef>,
) -> Vec<String> {
    let beyond_first = targets.len().saturating_sub(1);
    card.printed_rules()
        .iter()
        .filter(|rule| casting_static_rule_supported(rule))
        .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
        .filter(|modifier| own_casting_increase_supported(modifier))
        .filter_map(|modifier| modifier["manaCost"].as_str())
        .flat_map(|cost| std::iter::repeat_n(cost.to_string(), beyond_first))
        .collect()
}

/// Whether an own reduction is conditioned on the spell's chosen targets
/// (`if it targets ...`, CR 601.2c): it is read with those targets, beside
/// the declaration, never with the targetless total.
pub(super) fn own_reduction_reads_targets(modifier: &Value) -> bool {
    modifier.get("targetWhere").is_some() || modifier.get("targetCandidates").is_some()
}

/// The decision of the hand cards an alternative `exileCard` payment of
/// more than one card exiles (`exile two blue cards from your hand`); one
/// card keeps the `alternativeExileCard` decision.
pub(super) const ALTERNATIVE_EXILE_CARDS: &str = "alternativeExileCards";
/// The mana value of the card whose alternative exile declared X (`exile a
/// red card with mana value X from your hand`, CR 107.3).
pub(super) const ALTERNATIVE_EXILED_MANA_VALUE: &str = "alternativeExiledManaValue";

/// How many cards an alternative `exileCard` payment exiles (`count`, one
/// when absent).
pub(super) fn alternative_exile_count(cost: &Value) -> Option<usize> {
    match cost.get("count") {
        None => Some(1),
        Some(count) => integer_value(count)
            .filter(|count| *count >= 1)
            .and_then(|count| usize::try_from(count).ok()),
    }
}

/// The optional fields of an alternative `exileCard` payment: a card count,
/// and `declaresX: manaValue` for one exiled card whose mana value is X.
pub(super) fn alternative_exile_fields_supported(cost: &Value) -> bool {
    alternative_exile_count(cost).is_some()
        && cost.get("declaresX").is_none_or(|declares| {
            declares.as_str() == Some("manaValue") && alternative_exile_count(cost) == Some(1)
        })
}

/// The hand cards a declaration exiles for its alternative cost, in
/// declaration order.
pub(super) fn alternative_exile_ids(decisions: &BTreeMap<String, Value>) -> Vec<&str> {
    decisions
        .get("alternativeExileCard")
        .and_then(Value::as_str)
        .into_iter()
        .chain(
            decisions
                .get(ALTERNATIVE_EXILE_CARDS)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .collect()
}

/// The `exileCard` payment of an alternative cost, if any.
pub(super) fn alternative_exile_cost(ability: &Value) -> Option<&Value> {
    ability["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|cost| value_kind(cost) == Some("exileCard"))
}

/// One way to pay an alternative `exileCard` payment: the exiled hand
/// cards, and the X their mana value declares (`declaresX`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AlternativeExileChoice {
    pub cards: Vec<String>,
    pub x_value: Option<i64>,
}

impl AlternativeExileChoice {
    /// Records the choice on a casting declaration.
    pub(super) fn record(&self, decisions: &mut BTreeMap<String, Value>) {
        match self.cards.as_slice() {
            [card] => {
                decisions.insert(
                    "alternativeExileCard".to_string(),
                    Value::String(card.clone()),
                );
            }
            cards => {
                decisions.insert(
                    ALTERNATIVE_EXILE_CARDS.to_string(),
                    Value::Array(cards.iter().cloned().map(Value::String).collect()),
                );
            }
        }
        if let Some(x_value) = self.x_value {
            decisions.insert("xValue".to_string(), Value::from(x_value));
            decisions.insert(
                ALTERNATIVE_EXILED_MANA_VALUE.to_string(),
                Value::from(x_value),
            );
        }
    }
}

/// Every set of `count` distinct indices of `0..len`, in increasing order.
fn index_combinations(len: usize, count: usize) -> Vec<Vec<usize>> {
    if count == 0 || count > len {
        return Vec::new();
    }
    let mut combinations = Vec::new();
    let mut current = (0..count).collect::<Vec<_>>();
    loop {
        combinations.push(current.clone());
        let Some(position) = (0..count).rev().find(|&i| current[i] < len - count + i) else {
            return combinations;
        };
        current[position] += 1;
        for next in position + 1..count {
            current[next] = current[next - 1] + 1;
        }
    }
}

fn finalize_casting_mana_components(
    mut costs: Vec<String>,
    x_value: i64,
    generic_reduction: i32,
    minimum_mana: i32,
) -> Vec<String> {
    let resolved_x = x_value.max(0);
    for cost in &mut costs {
        *cost = cost.replace("{X}", &format!("{{{resolved_x}}}"));
    }

    remove_generic_mana_from_components(&mut costs, generic_reduction);

    let current_mana = costs.iter().fold(0_i32, |total, cost| {
        total.saturating_add(mana_cost_mana_amount(cost))
    });
    let floor = minimum_mana.max(0);
    if current_mana < floor {
        costs.push(format!("{{{}}}", floor - current_mana));
    }
    costs
}

impl GameEngine {
    pub(super) fn checked_casting_mana_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        casting_source: Option<&CardInstance>,
    ) -> Result<Vec<String>, EngineError> {
        self.checked_casting_mana_costs_with_adjustments(
            card,
            controller_id,
            decisions,
            casting_source,
            Vec::new(),
            0,
        )
    }

    pub(super) fn checked_casting_mana_costs_with_adjustments(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        casting_source: Option<&CardInstance>,
        caller_increases: Vec<String>,
        caller_generic_reduction: i32,
    ) -> Result<Vec<String>, EngineError> {
        let mut base_components =
            vec![self.selected_casting_base_mana_cost(card, controller_id, decisions)];
        base_components.extend(CastingMode::of(decisions).additional_costs);
        if decisions.get("useAlternativeCost").and_then(Value::as_bool) == Some(true) {
            let selected_alternative = self.selected_alternative_cost(card, decisions);
            let selected_mana_costs = selected_alternative
                .as_ref()
                .into_iter()
                .flat_map(|ability| ability["costs"].as_array().into_iter().flatten())
                .filter(|cost| value_kind(cost) == Some("payMana"))
                .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned))
                .collect::<Vec<_>>();
            let selected_has_mana_cost = !selected_mana_costs.is_empty();
            base_components.extend(selected_mana_costs);
            if !selected_has_mana_cost
                && let Some(cost) = decisions.get("alternativeManaCost").and_then(Value::as_str)
            {
                base_components.push(cost.to_string());
            }
        }
        self.checked_casting_mana_costs_for_base_components(
            card,
            controller_id,
            decisions,
            casting_source,
            base_components,
            caller_increases,
            caller_generic_reduction,
        )
    }

    #[cfg(test)]
    pub(super) fn casting_mana_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        self.checked_casting_mana_costs(card, controller_id, decisions, None)
            .expect("historical cost fixture must have a supported checked query")
    }
    #[cfg(test)]
    fn casting_mana_costs_with_adjustments(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        increases: Vec<String>,
        reduction: i32,
    ) -> Vec<String> {
        self.checked_casting_mana_costs_with_adjustments(
            card,
            controller_id,
            decisions,
            None,
            increases,
            reduction,
        )
        .expect("historical cost fixture must have a supported checked query")
    }
    #[cfg(test)]
    fn casting_mana_costs_for_base_components(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        base: Vec<String>,
        increases: Vec<String>,
        reduction: i32,
    ) -> Vec<String> {
        self.checked_casting_mana_costs_for_base_components(
            card,
            controller_id,
            decisions,
            None,
            base,
            increases,
            reduction,
        )
        .expect("historical cost fixture must have a supported checked query")
    }

    /// Validate and lock the selected generic payment substitution while the
    /// real source is still admitted in the world, before ANY payment mutates it.
    pub(super) fn checked_delve_payment_maximum(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
        casting_source: Option<&CardInstance>,
    ) -> Result<usize, EngineError> {
        let Some(value) = action.decisions.get(DELVE_CARDS) else {
            // A declared count is named by the payment choice before this
            // check; an unnamed positive count would reduce the cost for free.
            if declared_payment_count(&action.decisions, DELVE_CARDS).unwrap_or(0) > 0 {
                return Err(EngineError::new(
                    "delve cards must be chosen before the cost is paid",
                ));
            }
            return Ok(0);
        };
        let selected = value
            .as_array()
            .ok_or_else(|| EngineError::new("delve selection must be an array"))?;
        if selected.is_empty() {
            return Ok(0);
        }
        if !has_delve(card) {
            return Err(EngineError::new(
                "delve cards were selected for a spell without delve",
            ));
        }
        let ids = selected
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| EngineError::new("delve selection must contain card identities"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if ids.iter().copied().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err(EngineError::new("the same card cannot pay for delve twice"));
        }
        let player = self.player_index(&action.player_id)?;
        if ids.iter().any(|id| {
            casting_source.is_some_and(|source| source.instance_id == *id)
                || !self.state.players[player]
                    .graveyard
                    .iter()
                    .any(|card| card.instance_id == *id)
        }) {
            return Err(EngineError::new(
                "delve requires cards in the caster's graveyard other than the casting spell",
            ));
        }
        let mut decisions = action.decisions.clone();
        decisions.remove(DELVE_CARDS);
        decisions.remove(&payment_count_key(DELVE_CARDS));
        let costs =
            self.checked_casting_mana_costs(card, &action.player_id, &decisions, casting_source)?;
        let maximum = costs.iter().try_fold(0_usize, |total, cost| {
            total
                .checked_add(mana_cost_generic_amount(cost).max(0) as usize)
                .ok_or_else(|| EngineError::new("delve maximum exceeds usize"))
        })?;
        if ids.len() > maximum {
            return Err(EngineError::new(
                "delve cannot pay more than the spell's generic mana cost",
            ));
        }
        Ok(maximum)
    }

    pub(super) fn selected_alternative_cost(
        &self,
        card: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Value> {
        decisions
            .get("effectiveAlternativeCost")
            .filter(|ability| alternative_cost_supported(ability))
            .cloned()
            .or_else(|| {
                card.printed_rules().iter().find_map(|rule| {
                    (value_kind(rule) == Some("keywordAbility")
                        && alternative_cost_supported(&rule["ability"]))
                    .then(|| rule["ability"].clone())
                })
            })
    }

    pub(super) fn selected_casting_base_mana_cost(
        &self,
        card: &CardDefinition,
        _controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> String {
        match CastingMode::of(decisions).base {
            CastingBase::Waived => String::new(),
            CastingBase::Awaken => card
                .printed_rules()
                .iter()
                .find(|rule| {
                    value_kind(rule) == Some("keywordAbility")
                        && awaken_ability_supported(&rule["ability"])
                })
                .and_then(|rule| rule["ability"]["cost"]["manaCost"].as_str())
                .unwrap_or(&card.mana_cost)
                .to_string(),
            CastingBase::Foretell => decisions
                .get("foretellManaCost")
                .and_then(Value::as_str)
                .unwrap_or(&card.mana_cost)
                .to_string(),
            CastingBase::Impending => impending_mana_cost(card).unwrap_or_default().to_string(),
            CastingBase::Bestow => decisions
                .get("bestowManaCost")
                .and_then(Value::as_str)
                .unwrap_or(&card.mana_cost)
                .to_string(),
            CastingBase::Escape => escape_mana_cost(card).unwrap_or_default().to_string(),
            CastingBase::Mayhem => mayhem_mana_cost(card)
                .unwrap_or(&card.mana_cost)
                .to_string(),
            CastingBase::Flashback => flashback_mana_cost(card).unwrap_or_default().to_string(),
            CastingBase::Miracle => decisions
                .get("miracleManaCost")
                .and_then(Value::as_str)
                .unwrap_or(&card.mana_cost)
                .to_string(),
            CastingBase::Room(index) => room_mana_costs(card)
                .get(index)
                .cloned()
                .unwrap_or_else(|| card.mana_cost.clone()),
            CastingBase::Printed => card.mana_cost.clone(),
        }
    }

    /// The generic reduction total and the colored reductions (CR 118.7b-c)
    /// of the spell's own and global cost-reduction rules (CR 601.2f).
    fn checked_casting_reductions(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        casting_source: Option<&CardInstance>,
    ) -> Result<(i32, Vec<ColoredCastingReduction>), EngineError> {
        let context =
            cost_query::CastingQueryContext::spell(card, controller_id, decisions, casting_source);
        let mut total = 0_i32;
        let mut colored = Vec::new();
        for modifier in card
            .printed_rules()
            .iter()
            .filter(|rule| casting_static_rule_supported(rule))
            .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
            // CR 601.2f: a reduction the casting declaration states, scaled
            // by what its payment announced.
            .chain(casting_payment_schema::declared_cost_reductions(card))
        {
            if value_kind(modifier) != Some("reduceOwnGenericCastingCost")
                || own_reduction_reads_targets(modifier)
            {
                continue;
            }
            if modifier.get("condition").is_some_and(|condition| {
                // `if it's bargained` reads the bargain rule's own
                // announcement on this face (CR 702.166b), never another
                // optional cost's or a kicker's.
                !cast_events::declared_cast_choice_of_card(card, condition, decisions)
                    .unwrap_or_else(|| self.condition_value(condition, controller_id, decisions))
            }) {
                continue;
            }
            let amount = self.checked_cost_query_numeric(
                &modifier["amount"],
                &context,
                "own casting reduction amount",
            )?;
            total = total
                .checked_add(amount)
                .ok_or_else(|| EngineError::new("casting reduction total exceeds i32"))?;
            if let Some(reduction) = modifier.get("coloredMana") {
                let times = self.checked_cost_query_numeric(
                    &reduction["times"],
                    &context,
                    "own colored casting reduction multiplier",
                )?;
                colored.extend(colored_casting_reductions(reduction, times)?);
            }
        }
        let (global, global_colored) = self.checked_global_casting_cost_reductions(
            controller_id,
            card,
            decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                .unwrap_or("hand"),
            decisions,
            casting_source,
        )?;
        colored.extend(global_colored);
        let generic = total
            .checked_add(global)
            .and_then(|total| {
                total.checked_add(keyword_programs::alternative_cost_generic_reduction(
                    decisions,
                ))
            })
            .map(|amount| amount.max(0))
            .ok_or_else(|| EngineError::new("casting reduction total exceeds i32"))?;
        Ok((generic, colored))
    }

    pub(super) fn checked_casting_mana_costs_for_base_components(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        casting_source: Option<&CardInstance>,
        mut base_components: Vec<String>,
        caller_increases: Vec<String>,
        caller_generic_reduction: i32,
    ) -> Result<Vec<String>, EngineError> {
        base_components.extend(self.casting_additional_mana_costs(card, controller_id, decisions));
        base_components.extend(
            decisions
                .get("spliceManaCosts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned),
        );
        base_components.extend(caller_increases);
        base_components.extend(Self::cast_frame_cost_increases(decisions));

        // CR 601.2f: base or alternative plus increases, then reductions
        // (colored first, CR 118.7b-c spilling into generic), then floors;
        // Delve is a payment substitution applied after the total is locked.
        let (generic_reduction, colored_reductions) =
            self.checked_casting_reductions(card, controller_id, decisions, casting_source)?;
        let colored_excess =
            apply_colored_casting_reductions(&mut base_components, &colored_reductions)?;
        let mut finalized = finalize_casting_mana_components(
            base_components,
            decisions.get("xValue").and_then(Value::as_i64).unwrap_or(0),
            generic_reduction
                .checked_add(caller_generic_reduction.max(0))
                .and_then(|total| total.checked_add(colored_excess))
                .ok_or_else(|| EngineError::new("casting reduction total exceeds i32"))?,
            self.minimum_casting_mana(controller_id, card),
        );
        let delve_payment = if has_delve(card) {
            i32::try_from(declared_delve_payment(decisions)).unwrap_or(i32::MAX)
        } else {
            0
        };
        remove_generic_mana_from_components(&mut finalized, delve_payment);
        Ok(finalized)
    }

    /// Whether one chosen target satisfies an own reduction's target
    /// condition: a permanent of its `targetWhere` filter, or a member of
    /// its `targetCandidates`, the same candidate set a declared target of
    /// that selector has (`a blue spell`, `a spell or ability that targets
    /// a creature you control`, CR 115.1). Candidates are read without the
    /// targeting restrictions of the reducing spell itself.
    pub(super) fn own_reduction_target_matches(
        &self,
        modifier: &Value,
        controller_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) -> bool {
        if let Some(filter) = modifier.get("targetWhere") {
            return targets.values().any(|target| {
                let TargetRef::Permanent { instance_id } = target else {
                    return false;
                };
                self.permanent_position(instance_id)
                    .is_some_and(|(player_index, card_index)| {
                        self.permanent_matches_target_filter(
                            &self.state.players[player_index].battlefield[card_index],
                            filter,
                            controller_id,
                        )
                    })
            });
        }
        let Some(candidates) = modifier.get("targetCandidates") else {
            return false;
        };
        if targets.is_empty() {
            return false;
        }
        self.selection_candidates_with_decisions(controller_id, candidates, &BTreeMap::new(), false)
            .is_some_and(|members| targets.values().any(|target| members.contains(target)))
    }

    /// The ways the caster can pay an alternative cost's `exileCard`
    /// payment from their hand (CR 118.9, 601.2h): every set of `count`
    /// distinct matching hand cards, each with the X its card's mana value
    /// declares (`declaresX`, CR 107.3). `[None]` when the alternative cost
    /// exiles nothing; empty when no hand can pay it.
    pub(super) fn alternative_exile_choices(
        &self,
        ability: &Value,
        controller_id: &str,
    ) -> Vec<Option<AlternativeExileChoice>> {
        let Some(cost) = alternative_exile_cost(ability) else {
            return vec![None];
        };
        let (Some(count), Ok(player_index)) = (
            alternative_exile_count(cost),
            self.player_index(controller_id),
        ) else {
            return Vec::new();
        };
        let declares_x = cost["declaresX"].as_str() == Some("manaValue");
        let matching = self.state.players[player_index]
            .hand
            .iter()
            .filter(|candidate| matches_card_filter(&candidate.definition, &cost["where"]))
            .collect::<Vec<_>>();
        index_combinations(matching.len(), count)
            .into_iter()
            .map(|indices| {
                Some(AlternativeExileChoice {
                    cards: indices
                        .iter()
                        .map(|index| matching[*index].instance_id.clone())
                        .collect(),
                    x_value: declares_x
                        .then(|| i64::from(mana_value(&matching[indices[0]].definition))),
                })
            })
            .collect()
    }

    pub(super) fn declared_x_is_legal_for_selected_casting_cost(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        let declared_x = decisions.get("xValue").and_then(Value::as_i64).unwrap_or(0);
        // `exile a red card with mana value X` (CR 107.3): the alternative
        // payment declares X; no other value is legal with it.
        if decisions.get("useAlternativeCost").and_then(Value::as_bool) == Some(true)
            && self
                .selected_alternative_cost(card, decisions)
                .as_ref()
                .and_then(alternative_exile_cost)
                .is_some_and(|cost| cost["declaresX"].as_str() == Some("manaValue"))
        {
            return decisions
                .get(ALTERNATIVE_EXILED_MANA_VALUE)
                .and_then(Value::as_i64)
                == Some(declared_x);
        }
        if declared_x <= 0 || !card.mana_cost.contains("{X}") {
            return true;
        }
        if self
            .selected_casting_base_mana_cost(card, controller_id, decisions)
            .contains("{X}")
        {
            return true;
        }
        if self
            .casting_additional_mana_costs(card, controller_id, decisions)
            .iter()
            .any(|mana_cost| mana_cost.contains("{X}"))
        {
            return true;
        }
        if decisions.get("useAlternativeCost").and_then(Value::as_bool) != Some(true) {
            return false;
        }
        let selected = self.selected_alternative_cost(card, decisions);
        let selected_mana_costs = selected
            .as_ref()
            .into_iter()
            .flat_map(|ability| ability["costs"].as_array().into_iter().flatten())
            .filter(|cost| value_kind(cost) == Some("payMana"))
            .filter_map(|cost| cost["manaCost"].as_str())
            .collect::<Vec<_>>();
        let selected_cost_contains_x = if selected_mana_costs.is_empty() {
            decisions
                .get("alternativeManaCost")
                .and_then(Value::as_str)
                .is_some_and(|mana_cost| mana_cost.contains("{X}"))
        } else {
            selected_mana_costs
                .iter()
                .any(|mana_cost| mana_cost.contains("{X}"))
        };
        selected_cost_contains_x
    }
}

/// The activated ability whose total cost is being determined (CR 602.2b
/// applies CR 601.2f): who activates it, the object it is an ability of,
/// its class and the targets chosen before the cost (CR 601.2c).
pub(super) struct ActivationCostSubject<'a> {
    pub activator: &'a str,
    pub source: &'a CardInstance,
    pub on_battlefield: bool,
    pub class: Option<&'a str>,
    pub targets: &'a BTreeMap<String, TargetRef>,
}

/// The ability classes the activation paths name: `equip` and `cycling`
/// keyword abilities, loyalty abilities (CR 606.3) and the classes an
/// activated rule records (`abilityClass`).
const ACTIVATION_CLASSES: [&str; 7] = [
    "equip", "cycling", "loyalty", "boast", "powerUp", "exhaust", "forecast",
];

/// The class of an activated rule: its recorded keyword class, or `loyalty`
/// for an ability with a loyalty cost (CR 606.3).
pub(super) fn activation_rule_class(rule: &Value, loyalty_cost: bool) -> Option<&str> {
    rule.get("abilityClass")
        .and_then(Value::as_str)
        .or(loyalty_cost.then_some("loyalty"))
}

/// `modifyActivationCost`: a population of activated abilities without mana
/// abilities (those keep their printed costs while paying), and either a
/// generic reduction or an added fixed mana cost.
pub(super) fn modify_activation_cost_supported(modifier: &Value) -> bool {
    let abilities = &modifier["abilities"];
    let reduction = modifier
        .get("reduceGeneric")
        .map(|amount| integer_value(amount).is_some_and(|amount| amount > 0));
    let increase = modifier.get("addManaCost").map(|cost| {
        cost.as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
    });
    activation_population_supported(abilities)
        && matches!(
            (reduction, increase),
            (Some(true), None) | (None, Some(true))
        )
        && modifier.get("minimumOneMana").is_none_or(Value::is_boolean)
        && (modifier.get("minimumOneMana").is_none() || reduction == Some(true))
        && modifier.get("condition").is_none_or(condition_supported)
}

/// An activated-ability population a static modifier names: its class,
/// activators, sources and targeted object, without mana abilities (they
/// are activated while paying and keep their printed costs there).
pub(super) fn activation_population_supported(abilities: &Value) -> bool {
    abilities.is_object()
        && abilities.get("class").is_none_or(|class| {
            class
                .as_str()
                .is_some_and(|class| ACTIVATION_CLASSES.contains(&class))
        })
        && abilities
            .get("activators")
            .is_none_or(player_reference_supported)
        && abilities
            .get("sources")
            .is_none_or(static_object_selector_supported)
        && abilities
            .get("sourceWhere")
            .is_none_or(static_card_filter_supported)
        && abilities
            .get("target")
            .is_none_or(static_object_selector_supported)
        && abilities["excludesManaAbilities"].as_bool() == Some(true)
}

/// The mana value of cost components, counting each non-generic symbol once.
fn components_mana_value(costs: &[String]) -> i32 {
    costs
        .iter()
        .flat_map(|cost| parse_mana_symbols(cost))
        .map(|symbol| symbol.parse::<i32>().unwrap_or(1))
        .fold(0_i32, i32::saturating_add)
}

impl GameEngine {
    pub(super) fn activation_population_matches(
        &self,
        source: &CardInstance,
        abilities: &Value,
        subject: &ActivationCostSubject<'_>,
    ) -> bool {
        abilities
            .get("class")
            .is_none_or(|class| class.as_str() == subject.class)
            && abilities.get("activators").is_none_or(|activators| {
                self.event_player_reference_matches(activators, source, subject.activator)
            })
            && abilities.get("sources").is_none_or(|sources| {
                subject.on_battlefield
                    && Self::static_selector_matches(source, sources, subject.source)
            })
            // `of sources with the chosen name`: the ability's source in any
            // zone, read against the static source's stored choice.
            && abilities.get("sourceWhere").is_none_or(|filter| {
                self.activation_source_filter_matches(source, subject.source, filter)
            })
            && abilities.get("target").is_none_or(|target| {
                subject.targets.values().any(|chosen| {
                    let TargetRef::Permanent { instance_id } = chosen else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            Self::static_selector_matches(
                                source,
                                target,
                                &self.state.players[player_index].battlefield[card_index],
                            )
                        },
                    )
                })
            })
    }

    /// Applies the static activation cost modifications to an ability's
    /// mana cost components (CR 602.2b, 601.2f): increases join the total
    /// cost, then generic reductions apply, each floored reduction last and
    /// never below one mana.
    pub(super) fn adjust_activation_mana_costs(
        &self,
        costs: &mut Vec<String>,
        subject: &ActivationCostSubject<'_>,
    ) {
        let mut reduction = 0_i32;
        let mut floored = Vec::new();
        for (source, modifier) in self.battlefield_static_modifiers() {
            if value_kind(&modifier) != Some("modifyActivationCost")
                || !self.activation_population_matches(&source, &modifier["abilities"], subject)
                || modifier.get("condition").is_some_and(|condition| {
                    !self.condition_value_with_source(
                        condition,
                        &source.controller,
                        &BTreeMap::new(),
                        Some(&source),
                    )
                })
            {
                continue;
            }
            if let Some(cost) = modifier["addManaCost"].as_str() {
                costs.push(cost.to_string());
            }
            if let Some(amount) = integer_value(&modifier["reduceGeneric"]) {
                if modifier["minimumOneMana"].as_bool() == Some(true) {
                    floored.push(amount.max(0));
                } else {
                    reduction = reduction.saturating_add(amount.max(0));
                }
            }
        }
        if reduction > 0 {
            remove_generic_mana_from_components(costs, reduction);
        }
        for amount in floored {
            let allowed = amount.min(components_mana_value(costs).saturating_sub(1));
            if allowed > 0 {
                remove_generic_mana_from_components(costs, allowed);
            }
        }
    }

    /// The mana cost of a cycling ability of a card in hand after the static
    /// activation cost modifications (CR 702.29, 602.2b).
    pub(super) fn cycling_activation_mana_costs(
        &self,
        player_id: &str,
        card: &CardInstance,
        mana_cost: &str,
    ) -> Vec<String> {
        let mut costs = vec![mana_cost.to_string()];
        self.adjust_activation_mana_costs(
            &mut costs,
            &ActivationCostSubject {
                activator: player_id,
                source: card,
                on_battlefield: false,
                class: Some("cycling"),
                targets: &BTreeMap::new(),
            },
        );
        costs
    }
}

impl GameEngine {
    /// `duringCasterTurn` of a spell-population cost modifier (`except
    /// during its controller's turn`): whether it is the turn of the player
    /// casting the spell, who controls it (CR 601.2a). Absent, the modifier
    /// applies on every turn.
    pub(super) fn spell_caster_turn_matches(&self, modifier: &Value, caster_id: &str) -> bool {
        modifier
            .get("duringCasterTurn")
            .and_then(Value::as_bool)
            .is_none_or(|during| {
                (self.state.players[self.state.active_player].id == caster_id) == during
            })
    }

    /// Whether one of a spell's chosen targets is a permanent the selector
    /// names, relative to the static ability's source (CR 115.1, 601.2c).
    fn chosen_targets_match(
        &self,
        source: &CardInstance,
        selector: &Value,
        targets: &BTreeMap<String, TargetRef>,
    ) -> bool {
        targets.values().any(|chosen| {
            let TargetRef::Permanent { instance_id } = chosen else {
                return false;
            };
            self.permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    Self::static_selector_matches(
                        source,
                        selector,
                        &self.state.players[player_index].battlefield[card_index],
                    )
                })
        })
    }

    /// The static cost changes of spells that target an object (`Spells
    /// your opponents cast that target this creature cost {2} more to
    /// cast`): read once the targets are chosen, while the total cost is
    /// determined (CR 601.2c, 601.2f). Returns the generic reduction and the
    /// added mana costs.
    pub(super) fn spell_targeting_cost_adjustment(
        &self,
        player_id: &str,
        card: &CardDefinition,
        targets: &BTreeMap<String, TargetRef>,
    ) -> (i32, Vec<String>) {
        let mut reduction = 0_i32;
        let mut increases = Vec::new();
        for (source, modifier) in self.battlefield_static_modifiers() {
            let Some(selector) = modifier.get("spellTarget") else {
                continue;
            };
            if !self.chosen_targets_match(&source, selector, targets)
                || modifier.get("condition").is_some_and(|condition| {
                    !self.condition_value_with_source(
                        condition,
                        &source.controller,
                        &BTreeMap::new(),
                        Some(&source),
                    )
                })
            {
                continue;
            }
            match value_kind(&modifier) {
                Some("reduceCastingCost")
                    if self.event_player_reference_matches(
                        &modifier["player"],
                        &source,
                        player_id,
                    ) && (modifier["where"].is_null()
                        || matches_card_filter(card, &modifier["where"])) =>
                {
                    reduction =
                        reduction.saturating_add(integer_value(&modifier["amount"]).unwrap_or(0));
                }
                Some("additionalCastingCost")
                    if self.event_player_reference_matches(
                        &modifier["players"],
                        &source,
                        player_id,
                    ) && Self::static_card_filter_matches(&source, card, &modifier["where"])
                        && self.spell_caster_turn_matches(&modifier, player_id) =>
                {
                    if let Some(cost) = modifier["cost"]["manaCost"].as_str() {
                        increases.push(cost.to_string());
                    }
                }
                _ => {}
            }
        }
        (reduction.max(0), increases)
    }
}

/// The spell filter of a static casting-cost reduction. A printed card
/// filter, or one whose relation leaves share a characteristic with an
/// anchor the static source binds alone (`spells that share a card type
/// with the exiled card`, `creature spells that share a creature type with
/// this creature`, CR 105.4, 205.3). A relation is read on the spell being
/// cast only: the cast-history scopes (`firstEachTurn`, `castOrdinal`) and a
/// targeting reduction match earlier spells or targets without a source
/// preparation, so they keep the printed filter alone.
pub(super) fn reduction_spell_filter_supported(modifier: &Value) -> bool {
    let filter = &modifier["where"];
    if !object_relation_eval::filter_has_relation(filter) {
        return card_filter_supported(filter);
    }
    described_object_anchor::static_spell_filter_supported(filter)
        && modifier.get("firstEachTurn").is_none()
        && modifier.get("castOrdinal").is_none()
        && modifier.get("spellTarget").is_none()
}

/// A spell-target selector rides only on fixed generic deltas, which the
/// targeting adjustment reads (`spellTarget`).
pub(super) fn spell_target_modifier_supported(modifier: &Value) -> bool {
    modifier.get("spellTarget").is_none_or(|selector| {
        static_object_selector_supported(selector)
            && match value_kind(modifier) {
                Some("reduceCastingCost") => {
                    integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
                        && modifier.get("coloredMana").is_none()
                        && modifier.get("firstEachTurn").is_none()
                        && modifier.get("castOrdinal").is_none()
                        && modifier.get("sourceZone").is_none()
                        && modifier.get("sourceZoneNot").is_none()
                        && modifier.get("spellOwner").is_none()
                }
                Some("additionalCastingCost") => value_kind(&modifier["cost"]) == Some("payMana"),
                _ => false,
            }
    })
}

/// The decision naming the static alternative cost a cast selected: its
/// source identity and the exact modifier, revalidated before the cast.
pub(super) const STATIC_ALTERNATIVE_COST: &str = "staticAlternativeCostAuthorization";
/// The source whose once-each-turn alternative cost the cast used.
const STATIC_ALTERNATIVE_COST_SOURCE: &str = "staticAlternativeCostSource";
/// The zones a static alternative cost may name. It never permits a cast:
/// the card must already be castable from that zone (CR 118.9, 601.2a-b).
const STATIC_ALTERNATIVE_COST_ZONES: [&str; 2] = ["exile", "graveyard"];

/// `alternativeCastingCost` (CR 118.9): a static alternative mana cost for
/// spells its players cast from a zone through some other permission
/// (`you may pay {0} rather than pay the mana cost for a spell you cast
/// from exile`). It needs a supported player population, card filter and
/// mana cost; its once-each-turn and controller-turn windows are optional.
pub(super) fn static_alternative_cost_supported(modifier: &Value) -> bool {
    let Some(fields) = modifier.as_object() else {
        return false;
    };
    fields.keys().all(|key| {
        matches!(
            key.as_str(),
            "kind"
                | "players"
                | "sourceZone"
                | "where"
                | "alternativeManaCost"
                | "onceEachTurn"
                | "duringControllerTurnOnly"
        )
    }) && matches!(
        value_kind(&modifier["players"]),
        Some("eachPlayer" | "opponentsOf" | "controllerOf")
    ) && modifier["sourceZone"]
        .as_str()
        .is_some_and(|zone| STATIC_ALTERNATIVE_COST_ZONES.contains(&zone))
        && static_card_filter_supported(&modifier["where"])
        && modifier["alternativeManaCost"]
            .as_str()
            .is_some_and(|cost| !cost.is_empty() && !cost.contains("{X}"))
        && modifier.get("onceEachTurn").is_none_or(Value::is_boolean)
        && modifier
            .get("duringControllerTurnOnly")
            .is_none_or(Value::is_boolean)
}

/// The alternative mana cost a declaration selected through a static
/// alternative cost (CR 601.2f: the total before increases and reductions).
pub(super) fn static_alternative_mana_cost(decisions: &BTreeMap<String, Value>) -> Option<&str> {
    decisions
        .get(STATIC_ALTERNATIVE_COST)
        .and_then(|authorization| authorization["policy"]["alternativeManaCost"].as_str())
}

impl GameEngine {
    /// Whether `modifier` of `source` offers `player_id` its alternative
    /// cost for `card` cast from `source_zone` now: its population, filter,
    /// controller-turn window, and once-each-turn use by this source.
    pub(super) fn static_alternative_cost_applies(
        &self,
        source: &CardInstance,
        modifier: &Value,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
    ) -> bool {
        value_kind(modifier) == Some("alternativeCastingCost")
            && static_alternative_cost_supported(modifier)
            && modifier["sourceZone"].as_str() == Some(source_zone)
            && match value_kind(&modifier["players"]) {
                Some("eachPlayer") => true,
                Some("opponentsOf") => source.controller != player_id,
                Some("controllerOf") => source.controller == player_id,
                _ => false,
            }
            && matches_card_filter(&card.definition, &modifier["where"])
            // "During your turn": the window belongs to the source's
            // controller, whichever population the cost is offered to.
            && (modifier["duringControllerTurnOnly"].as_bool() != Some(true)
                || self.state.players[self.state.active_player].id == source.controller)
            && (modifier["onceEachTurn"].as_bool() != Some(true)
                || !self.state.events.iter().any(|event| {
                    event.turn_number == self.state.turn_number
                        && event.kind == "spellCast"
                        && event.player_id.as_deref() == Some(player_id)
                        && event.detail["decisions"][STATIC_ALTERNATIVE_COST_SOURCE].as_str()
                            == Some(source.instance_id.as_str())
                }))
    }

    /// The declarations that pay a static alternative cost instead of the
    /// card's mana cost, one copy of each ordinary declaration per applying
    /// source and policy. The ordinary declarations remain offered: the
    /// alternative cost is optional (CR 118.9).
    pub(super) fn static_alternative_cost_declarations(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
        declarations: &[CastingDeclaration],
    ) -> Result<Vec<CastingDeclaration>, EngineError> {
        let mut seen = Vec::<(String, Value)>::new();
        let mut alternatives = Vec::new();
        for (source, modifier) in self.battlefield_static_modifiers() {
            if !self.static_alternative_cost_applies(
                &source,
                &modifier,
                player_id,
                card,
                source_zone,
            ) || seen
                .iter()
                .any(|(id, policy)| id == &source.instance_id && policy == &modifier)
            {
                continue;
            }
            seen.push((source.instance_id.clone(), modifier.clone()));
            let identity = object_identity::object_identity_of(&source)?;
            for declaration in declarations
                .iter()
                .filter(|d| CastingMode::of(&d.decisions).uses_ordinary_base())
            {
                let mut declaration = declaration.clone();
                declaration
                    .decisions
                    .insert("withoutPayingManaCost".into(), json!(true));
                declaration.decisions.insert(
                    STATIC_ALTERNATIVE_COST.into(),
                    json!({"source": identity, "policy": modifier}),
                );
                declaration.decisions.insert(
                    STATIC_ALTERNATIVE_COST_SOURCE.into(),
                    json!(source.instance_id),
                );
                if self.declared_x_is_legal_for_selected_casting_cost(
                    &card.definition,
                    player_id,
                    &declaration.decisions,
                ) {
                    alternatives.push(declaration);
                }
            }
        }
        Ok(alternatives)
    }

    /// Revalidates a selected static alternative cost before any cost or
    /// stack mutation: the same source incarnation still has the same
    /// policy, and it still applies to the card in its cast zone.
    pub(super) fn validate_static_alternative_cost(
        &self,
        action: &LegalAction,
    ) -> Result<(), EngineError> {
        let Some(authorization) = action.decisions.get(STATIC_ALTERNATIVE_COST) else {
            return Ok(());
        };
        let invalid = || EngineError::new("selected static alternative cost is no longer active");
        let zone = action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if action.kind != ActionKind::CastSpell
            || action
                .decisions
                .get("withoutPayingManaCost")
                .and_then(Value::as_bool)
                != Some(true)
        {
            return Err(EngineError::new("invalid static alternative cost mode"));
        }
        let card_id = action.card_instance_id.as_deref().ok_or_else(invalid)?;
        let player = self.player_index(&action.player_id)?;
        let cards = match zone {
            "exile" => &self.state.players[player].exile,
            "graveyard" => &self.state.players[player].graveyard,
            _ => return Err(invalid()),
        };
        let card = cards
            .iter()
            .find(|card| card.instance_id == card_id)
            .ok_or_else(invalid)?;
        let identity: object_identity::ObjectIdentity =
            serde_json::from_value(authorization["source"].clone()).map_err(|_| invalid())?;
        let policy = &authorization["policy"];
        let (source, modifier) = self
            .battlefield_static_modifiers()
            .into_iter()
            .find(|(source, modifier)| {
                source.instance_id == identity.instance_id && modifier == policy
            })
            .ok_or_else(invalid)?;
        if object_identity::object_identity_of(&source)? != identity
            || action
                .decisions
                .get(STATIC_ALTERNATIVE_COST_SOURCE)
                .and_then(Value::as_str)
                != Some(identity.instance_id.as_str())
            || !self.static_alternative_cost_applies(
                &source,
                &modifier,
                &action.player_id,
                card,
                zone,
            )
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "casting_cost_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cost_modification_x_tests.rs"]
mod cost_modification_x_tests;

/// One mana cost from the total cost's components: their generic amounts
/// summed first, then every other symbol in order (`{1}{R}` + `{1}` is
/// `{2}{R}`). A cost with nothing to pay is `{0}`.
pub(super) fn combined_mana_cost(components: &[String]) -> String {
    let generic = components
        .iter()
        .map(|cost| mana_cost_generic_amount(cost).max(0))
        .sum::<i32>();
    let symbols = components
        .iter()
        .flat_map(|cost| parse_mana_symbols(cost))
        .filter(|symbol| symbol.parse::<i32>().is_err())
        .map(|symbol| format!("{{{symbol}}}"))
        .collect::<String>();
    match (generic, symbols.is_empty()) {
        (0, false) => symbols,
        (generic, _) => format!("{{{generic}}}{symbols}"),
    }
}

impl GameEngine {
    /// The total mana cost an offered cast pays: its selected base or
    /// alternative cost with every increase and reduction applied (CR
    /// 601.2f), from the characteristics the cast uses (an Adventure, a back
    /// face). `None` when the cost cannot be queried.
    pub(super) fn offered_cast_cost(&self, action: &LegalAction) -> Option<String> {
        if action.kind != ActionKind::CastSpell {
            return None;
        }
        let (source, definition) = self.offered_casting_definition(action)?;
        self.checked_casting_mana_costs(
            &definition,
            &action.player_id,
            &action.decisions,
            Some(source),
        )
        .ok()
        .map(|components| combined_mana_cost(&components))
    }

    /// The card an offered cast is made from, with the characteristics it is
    /// cast with.
    pub(super) fn offered_casting_definition(
        &self,
        action: &LegalAction,
    ) -> Option<(&CardInstance, CardDefinition)> {
        let instance_id = action.card_instance_id.as_deref()?;
        let source = self.card_outside_battlefield(instance_id)?;
        let definition =
            adventure::casting_definition(&action.decisions, source.definition.to_definition())
                .ok()?;
        let definition =
            self.transformed_casting_definition(&action.decisions, Some(instance_id), definition);
        Some((source, definition))
    }
}
