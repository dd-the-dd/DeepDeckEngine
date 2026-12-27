use super::super::{CommitPoint, MachineResult, OracleTokenCursor};
use super::{
    AbilityTargetCondition, ManaCostNode, NumericAtom, SpellCastQueryNode, SpellCasterScope,
    recognize_mana_cost, recognize_numeric_atom, recognize_spell_cast_collection,
    recognize_target_relative, target_relative_follows,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The direction of a cost adjustment (CR 601.2f, 602.2b): an increase adds
/// its mana to the total cost, a reduction takes generic mana from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CostAdjustmentDirection {
    More,
    Less,
}

/// The shared cost-adjustment delta `COST more|less` of every cost-adjusting
/// parent (`costs {2} more to cast`, `costs {1} less to activate`). The
/// parent owns its subject, the adjusted action (`to cast`, `to activate`)
/// and its own diagnostic state; this child reads the mana atom and the
/// direction only.
pub(in crate::oracle::canonical) fn recognize_cost_delta(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ManaCostNode, CostAdjustmentDirection)> {
    let cost = recognize_mana_cost(cursor)?;
    let direction = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("more") => CostAdjustmentDirection::More,
        Some("less") => CostAdjustmentDirection::Less,
        _ => return Err(cursor.fail("`more` or `less`")),
    };
    cursor.consume(match direction {
        CostAdjustmentDirection::More => "more",
        CostAdjustmentDirection::Less => "less",
    })?;
    Ok((cost, direction))
}

/// What one copy of an own-spell increase is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum OwnSpellIncreaseUnit {
    /// `for each target beyond the first` (strive, CR 702.108): counted on
    /// the targets chosen before the total cost is determined (CR 601.2c).
    TargetBeyondFirst,
}

/// `This spell costs COST more to cast UNIT.`: the spell subject of the
/// cost-adjustment frame in the increase direction (CR 601.2f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct OwnSpellCostIncreaseNode {
    pub cost: ManaCostNode,
    pub unit: OwnSpellIncreaseUnit,
}

/// Reads an own-spell cost increase. The frame is committed once `more`
/// names the increase direction; a reduction is left to its own reader.
pub(in crate::oracle::canonical) fn recognize_own_spell_cost_increase(
    cursor: &mut OracleTokenCursor<'_>,
    commit: &mut CommitPoint,
) -> MachineResult<OwnSpellCostIncreaseNode> {
    cursor.enter("own-spell-cost-increase.subject");
    cursor.consume_phrase(&["this", "spell", "costs"])?;
    cursor.enter("own-spell-cost-increase.cost");
    let cost = recognize_mana_cost(cursor)?;
    cursor.enter("own-spell-cost-increase.direction");
    cursor.consume("more")?;
    commit.commit();
    cursor.require(
        !cost.contains_variable_x(),
        "a fixed additional mana cost without {X}",
    )?;
    cursor.consume_phrase(&["to", "cast"])?;
    cursor.enter("own-spell-cost-increase.unit");
    cursor.consume_phrase(&["for", "each", "target", "beyond", "the", "first"])?;
    cursor.enter("own-spell-cost-increase.terminator");
    cursor.consume(".")?;
    cursor.enter("own-spell-cost-increase.complete");
    cursor.finish()?;
    Ok(OwnSpellCostIncreaseNode {
        cost,
        unit: OwnSpellIncreaseUnit::TargetBeyondFirst,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellCostIncreaseNode {
    pub spells: SpellCastQueryNode,
    pub cost: ManaCostNode,
    /// `that target OBJECT`: matched against the spell's chosen targets
    /// (CR 601.2c, 601.2f).
    pub target: Option<AbilityTargetCondition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpellCostIncreaseState {
    Spells,
    CasterScope,
    CostAction,
    Cost,
    Increase,
    CastAction,
    Terminator,
    Complete,
}

/// Recognizes a fixed additional casting cost applied to a typed collection
/// of spells. The object collection child owns card characteristics, Boolean
/// composition, the spell domain, and the optional caster relation. The mana
/// child owns the complete cost atom. This parent owns only the cost-increase
/// envelope and its punctuation.
pub(in crate::oracle::canonical) fn recognize_spell_cost_increase(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<SpellCostIncreaseNode> {
    recognize_spell_cost_increase_with_names(cursor, &[], None)
}

/// The same envelope, with the source's name links for a targeted object
/// named by the card (`Spells your opponents cast that target NAME`).
pub(in crate::oracle::canonical) fn recognize_spell_cost_increase_with_names(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<SpellCostIncreaseNode> {
    let mut state = SpellCostIncreaseState::Spells;
    let mut spells = None;
    let mut cost = None;
    let mut target = None;

    loop {
        state = match state {
            SpellCostIncreaseState::Spells => {
                cursor.enter("static.spell-cost-increase.spells");
                spells = Some(recognize_spell_cast_collection(cursor)?);
                SpellCostIncreaseState::CasterScope
            }
            SpellCostIncreaseState::CasterScope => {
                cursor.enter("static.spell-cost-increase.caster-scope");
                let query = spells
                    .as_ref()
                    .ok_or_else(|| cursor.fail("a populated spell collection"))?;
                cursor.require(
                    !matches!(query.caster, Some(SpellCasterScope::NotAbilityController)),
                    "all players, the ability controller, or opponents of the ability controller",
                )?;
                SpellCostIncreaseState::CostAction
            }
            SpellCostIncreaseState::CostAction => {
                if target_relative_follows(cursor) {
                    cursor.enter("static.spell-cost-increase.target");
                    target = Some(recognize_target_relative(cursor, name_links, name_failure)?);
                }
                cursor.enter("static.spell-cost-increase.cost-action");
                cursor.consume("cost")?;
                SpellCostIncreaseState::Cost
            }
            SpellCostIncreaseState::Cost => {
                cursor.enter("static.spell-cost-increase.cost");
                let parsed = recognize_mana_cost(cursor)?;
                cursor.require(
                    !parsed.contains_variable_x(),
                    "a fixed additional mana cost without {X}",
                )?;
                cost = Some(parsed);
                SpellCostIncreaseState::Increase
            }
            SpellCostIncreaseState::Increase => {
                cursor.enter("static.spell-cost-increase.increase");
                cursor.consume("more")?;
                SpellCostIncreaseState::CastAction
            }
            SpellCostIncreaseState::CastAction => {
                cursor.enter("static.spell-cost-increase.cast-action");
                cursor.consume_phrase(&["to", "cast"])?;
                SpellCostIncreaseState::Terminator
            }
            SpellCostIncreaseState::Terminator => {
                cursor.enter("static.spell-cost-increase.terminator");
                cursor.consume(".")?;
                SpellCostIncreaseState::Complete
            }
            SpellCostIncreaseState::Complete => {
                cursor.enter("static.spell-cost-increase.complete");
                cursor.finish()?;
                return Ok(SpellCostIncreaseNode {
                    spells: cursor.require_value(spells, "a populated spell collection")?,
                    cost: cursor.require_value(cost, "a populated additional mana cost")?,
                    target,
                });
            }
        };
    }
}

/// What a spell-population cost frame does to each spell's total cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellPopulationCostAdjustment {
    /// `cost(s) COST more to cast`: an increase added to the total cost
    /// (CR 601.2f).
    Increase(ManaCostNode),
    /// `that would cost less than N mana to cast cost(s) N mana to cast`: a
    /// floor of the total cost, applied after every increase and reduction
    /// and before payment substitutions (CR 601.2f).
    Floor(i64),
}

/// A cost frame over a population of spells (CR 601.2f): `Each spell
/// costs {3} more to cast except during its controller's turn.`, `each
/// spell that would cost less than three mana to cast costs three mana to
/// cast.` The spell population is the shared spell-cast query; the frame
/// owns only its adjustment and the spell-relative turn clause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellPopulationCostNode {
    pub spells: SpellCastQueryNode,
    pub adjustment: SpellPopulationCostAdjustment,
    /// `[except] during its controller's turn`: whether it is the turn of
    /// the spell's controller, the player casting it (CR 601.2a); `None`
    /// when the frame applies on every turn.
    pub during_caster_turn: Option<bool>,
    /// `for each [other] spell that player has cast this turn` (CR 601.2f):
    /// the increase is added once per spell its caster cast earlier this
    /// turn. The spell being cast has no cast record yet (CR 601.2i), so
    /// `other` restates the same count.
    pub per_caster_spell_this_turn: bool,
}

/// The frame grammar (one sentence; a trailing reminder of a floor is
/// read with it):
///
/// ```text
/// Frame     := Subject Verb Body "." [FloorReminder]
/// Subject   := "each" SPELL-SET [Threshold]          (singular, `costs`)
///            | SPELL-SET [Threshold]                 (plural, `cost`)
/// Threshold := "that" "would" "cost" "less" "than" N "mana" "to" "cast"
/// Body      := COST "more" "to" "cast" [TurnClause]
///            | N "mana" "to" "cast"                  (with its Threshold)
/// TurnClause:= ["except"] "during" "its" "controller's" "turn"
/// PerEvent  := "for" "each" ["other"] "spell" ("that" "player" "has" |
///              "they" "have") "cast" "this" "turn"
/// ```
///
/// The frame is committed once its adjustment (`more`, `N mana to cast`)
/// follows a spell population; before that nothing is claimed, so a
/// battlefield subject or a reduction keeps its own frame.
pub(in crate::oracle::canonical) fn recognize_spell_population_cost_frame(
    cursor: &mut OracleTokenCursor<'_>,
    commit: &mut CommitPoint,
) -> MachineResult<SpellPopulationCostNode> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    cursor.enter("spell-population-cost.subject");
    let each = word(cursor, 0, "each");
    if each {
        cursor.consume("each")?;
    }
    // `that would cost less than N mana to cast` closes the spell noun
    // phrase; the shared spell query reads the words before it.
    let threshold_at = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| *raw != "." && *raw != ",")
        .find(|(offset, _)| {
            word(cursor, *offset, "that")
                && word(cursor, offset + 1, "would")
                && word(cursor, offset + 2, "cost")
        })
        .map(|(offset, _)| cursor.position() + offset);
    let spells = match threshold_at {
        Some(end) => cursor.bounded(end, recognize_spell_cast_collection)?,
        None => recognize_spell_cast_collection(cursor)?,
    };
    cursor.enter("spell-population-cost.caster-scope");
    cursor.require(
        !matches!(
            spells.caster,
            Some(SpellCasterScope::NotAbilityController | SpellCasterScope::EventPlayer)
        ),
        "spells cast by every player, the ability controller, or its opponents",
    )?;
    let threshold = if threshold_at.is_some() {
        cursor.enter("spell-population-cost.threshold");
        cursor.consume_phrase(&["that", "would", "cost", "less", "than"])?;
        let amount = recognize_fixed_mana_amount(cursor)?;
        cursor.consume_phrase(&["mana", "to", "cast"])?;
        Some(amount)
    } else {
        None
    };
    cursor.enter("spell-population-cost.verb");
    cursor.consume(if each { "costs" } else { "cost" })?;
    cursor.enter("spell-population-cost.body");
    let mut per_caster_spell_this_turn = false;
    let (adjustment, during_caster_turn) = if cursor
        .peek_token()
        .is_some_and(|token| token.token_type == "manaSymbol")
    {
        let cost = recognize_mana_cost(cursor)?;
        cursor.require(
            !cost.contains_variable_x(),
            "a fixed additional mana cost without {X}",
        )?;
        cursor.enter("spell-population-cost.increase");
        // A reduction (`less`) belongs to the reduction frame.
        cursor.consume("more")?;
        commit.commit();
        cursor.consume_phrase(&["to", "cast"])?;
        cursor.require(
            threshold.is_none(),
            "an increase without a total-cost threshold",
        )?;
        per_caster_spell_this_turn = recognize_optional_caster_spell_count(cursor)?;
        let turn = recognize_optional_caster_turn_clause(cursor)?;
        (SpellPopulationCostAdjustment::Increase(cost), turn)
    } else {
        cursor.enter("spell-population-cost.floor");
        let amount = recognize_fixed_mana_amount(cursor)?;
        cursor.consume_phrase(&["mana", "to", "cast"])?;
        commit.commit();
        // CR 601.2f: `costs N mana` is a floor only for the spells that
        // would cost less than N; it never sets a greater total lower.
        cursor.require(
            threshold == Some(amount),
            "`that would cost less than N mana to cast` naming the same floor",
        )?;
        (SpellPopulationCostAdjustment::Floor(amount), None)
    };
    cursor.enter("spell-population-cost.terminator");
    cursor.consume(".")?;
    if let SpellPopulationCostAdjustment::Floor(amount) = adjustment {
        recognize_optional_floor_reminder(cursor, amount)?;
    }
    cursor.enter("spell-population-cost.complete");
    cursor.finish()?;
    Ok(SpellPopulationCostNode {
        spells,
        adjustment,
        during_caster_turn,
        per_caster_spell_this_turn,
    })
}

/// `for each [other] spell that player has cast this turn` after an
/// increase: `that player` (or `they`) is the caster of the spell whose
/// cost is determined, the antecedent the population's caster names.
fn recognize_optional_caster_spell_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<bool> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !(word(cursor, 0, "for") && word(cursor, 1, "each")) {
        return Ok(false);
    }
    cursor.enter("spell-population-cost.per-caster-spell");
    cursor.consume_phrase(&["for", "each"])?;
    if word(cursor, 0, "other") {
        cursor.consume("other")?;
    }
    cursor.consume("spell")?;
    if word(cursor, 0, "they") {
        cursor.consume_phrase(&["they", "have"])?;
    } else {
        cursor.consume_phrase(&["that", "player", "has"])?;
    }
    cursor.consume_phrase(&["cast", "this", "turn"])?;
    Ok(true)
}

/// A positive fixed amount of mana (`three`, `3`).
fn recognize_fixed_mana_amount(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(amount) if amount > 0 => Ok(amount),
        _ => Err(cursor.fail("a positive fixed amount of mana")),
    }
}

/// `[except] during its controller's turn` after a spell-population
/// adjustment: whether it is the turn of the player casting the spell.
fn recognize_optional_caster_turn_clause(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<bool>> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let except = word(cursor, 0, "except");
    if !(except || word(cursor, 0, "during")) {
        return Ok(None);
    }
    cursor.enter("spell-population-cost.caster-turn");
    if except {
        cursor.consume("except")?;
    }
    cursor.consume_phrase(&["during", "its"])?;
    cursor.require(
        cursor.peek().is_some_and(|raw| {
            raw.replace('\u{2019}', "'")
                .eq_ignore_ascii_case("controller's")
        }),
        "`its controller's turn` naming the spell's controller",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume("turn")?;
    Ok(Some(!except))
}

/// The reminder of a total-cost floor (CR 601.2f): `(Additional mana in the
/// cost may be paid with any color of mana or colorless mana. For example, a
/// spell that would cost COST to cast costs COST' to cast instead.)`. The
/// example restates the floor: COST is below it and COST' reaches it.
fn recognize_optional_floor_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    floor: i64,
) -> MachineResult<()> {
    if cursor.peek() != Some("(") {
        return Ok(());
    }
    cursor.enter("reminder.cost-floor");
    cursor.consume_phrase(&[
        "(",
        "additional",
        "mana",
        "in",
        "the",
        "cost",
        "may",
        "be",
        "paid",
        "with",
        "any",
        "color",
        "of",
        "mana",
        "or",
        "colorless",
        "mana",
        ".",
        "for",
        "example",
        ",",
        "a",
        "spell",
        "that",
        "would",
        "cost",
    ])?;
    let before = recognize_mana_cost(cursor)?;
    cursor.consume_phrase(&["to", "cast", "costs"])?;
    let after = recognize_mana_cost(cursor)?;
    cursor.enter("reminder.cost-floor.example");
    let value = |cost: &ManaCostNode| cost.fixed_runtime_mana_value().ok().map(i64::from);
    cursor.require(
        value(&before).is_some_and(|before| before < floor) && value(&after) == Some(floor),
        "an example spell raised to the floor",
    )?;
    cursor.consume_phrase(&["to", "cast", "instead", ".", ")"])
}

#[cfg(test)]
#[path = "spell_cost_increase_tests.rs"]
mod tests;
