//! `double` over a numeric characteristic (CR 701.10). The verb's operand is
//! a typed numeric slot: an object's power, toughness or both, or a player's
//! life total. Each reading is a typed expansion into an existing primitive
//! action, never a combined operation:
//!
//! - `double OBJECT's power [and toughness] DURATION` / `double the power
//!   [and toughness] of OBJECT DURATION`: the object gets +X/+Y for that
//!   duration, where X and Y are its power and toughness as the effect
//!   begins (CR 701.10b, 701.10c). The ordinary temporary stat change reads
//!   the same object's characteristic through the shared bound-object
//!   property.
//! - `double your life total`: you gain life equal to your life total
//!   (CR 701.10d).
//!
//! `double the number of COUNTER counters` keeps its own reader
//! (`put_counters.rs`); the dispatcher sends only the other readings here.
//! Unsupported operands (a collection whose members each double their own
//! value, mana, another player's life total) fail explicitly.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectRecognitionContext, GainLifeEffectNode, LocalEffectNode, LocalPlayerReference,
    NumericExpression, ObjectCardType, ObjectPredicate, PermanentEffectReference,
    PermanentOperandNode, PlayerNumericFact, PowerToughnessDeltaNode, SelectorNumericProperty,
    TargetBinding, TemporaryPowerToughnessNode,
};

/// Which numeric characteristics of an object a `double` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DoubledStats {
    Power,
    Toughness,
    PowerAndToughness,
}

impl DoubledStats {
    fn doubles_power(self) -> bool {
        matches!(self, Self::Power | Self::PowerAndToughness)
    }

    fn doubles_toughness(self) -> bool {
        matches!(self, Self::Toughness | Self::PowerAndToughness)
    }
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Whether the `double` at the cursor is the counter-doubling reading that
/// `put_counters.rs` owns (`double the number of ...`).
pub(in crate::oracle::canonical) fn double_counters_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 1, "the") && word_at(cursor, 2, "number") && word_at(cursor, 3, "of")
}

/// `power`, `toughness` or `power and toughness` at the cursor.
fn recognize_doubled_stats(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<DoubledStats> {
    cursor.enter("effect.double-characteristic.stats");
    if word_at(cursor, 0, "power") && word_at(cursor, 1, "and") && word_at(cursor, 2, "toughness") {
        cursor.consume_phrase(&["power", "and", "toughness"])?;
        return Ok(DoubledStats::PowerAndToughness);
    }
    if word_at(cursor, 0, "power") {
        cursor.consume("power")?;
        return Ok(DoubledStats::Power);
    }
    if word_at(cursor, 0, "toughness") {
        cursor.consume("toughness")?;
        return Ok(DoubledStats::Toughness);
    }
    Err(cursor.fail("`power`, `toughness` or `power and toughness` after `double`"))
}

/// The one object whose characteristic the stat change reads: the same
/// object the operand names. A collection would need each member's own
/// value, which one temporary stat change does not express; it is refused.
fn doubled_object_reference(
    cursor: &OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
) -> MachineResult<PermanentEffectReference> {
    match operand {
        PermanentOperandNode::Reference(source) => Ok(PermanentEffectReference::Source(*source)),
        PermanentOperandNode::BoundReference(reference) => Ok(*reference),
        PermanentOperandNode::Targets(targets) => {
            let [slot] = targets.slots.as_slice() else {
                return Err(cursor.fail("one target slot whose own characteristic is doubled"));
            };
            if slot.cardinality.minimum != 1 || slot.cardinality.maximum != 1 {
                return Err(cursor.fail("exactly one target whose own characteristic is doubled"));
            }
            let effect_index = cursor
                .binding_environment()
                .and_then(|environment| environment.effect_index)
                .ok_or_else(|| {
                    cursor.fail("the enclosing program's index for the doubled target")
                })?;
            Ok(PermanentEffectReference::Target(TargetBinding {
                effect_index,
                slot_index: 0,
            }))
        }
        PermanentOperandNode::Collection { .. } | PermanentOperandNode::Chosen(_) => {
            Err(cursor.fail(
                "a single object; doubling each member of a collection reads each member's own value",
            ))
        }
    }
}

/// The object's characteristic as the effect begins, or zero when the
/// characteristic is not doubled.
fn doubled_amount(
    cursor: &OracleTokenCursor<'_>,
    reference: PermanentEffectReference,
    doubled: bool,
    property: SelectorNumericProperty,
) -> MachineResult<NumericExpression> {
    if !doubled {
        return Ok(NumericExpression::from(0_i64));
    }
    super::bound_object_numeric_property(
        reference,
        property,
        ObjectPredicate::CardType(ObjectCardType::Creature),
    )
    .map_err(|expected| cursor.fail(expected))
}

/// `double ...` other than the counter reading. The caller has checked the
/// lemma and excluded `double strike` and `double the number of`.
pub(in crate::oracle::canonical) fn recognize_double_characteristic_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.double-characteristic.action");
    cursor.consume("double")?;
    cursor.enter("effect.double-characteristic.operand");
    // CR 701.10d: the player gains life equal to their life total. The
    // life total is the shared player numeric fact; only the controller's
    // current life total is doubled here.
    let mut trial = cursor.clone();
    if let Ok(
        amount @ NumericExpression::PlayerFact {
            player: LocalPlayerReference::Controller,
            fact: PlayerNumericFact::LifeTotal,
        },
    ) = super::recognize_player_numeric_fact(&mut trial)
    {
        *cursor = trial;
        cursor.enter("effect.double-characteristic.life-total");
        return Ok(LocalEffectNode::GainLife(GainLifeEffectNode {
            player: LocalPlayerReference::Controller,
            amount,
        }));
    }
    let (operand, stats) = if word_at(cursor, 0, "the")
        && (word_at(cursor, 1, "power") || word_at(cursor, 1, "toughness"))
    {
        // `the power [and toughness] of OBJECT`: the shared permanent operand.
        cursor.consume("the")?;
        let stats = recognize_doubled_stats(cursor)?;
        cursor.enter("effect.double-characteristic.of");
        cursor.consume("of")?;
        cursor.enter("effect.double-characteristic.object");
        let operand = super::recognize_contextual_permanent_operand(
            cursor,
            name_links,
            name_failure,
            context,
        )?;
        (operand, stats)
    } else if word_at(cursor, 0, "the") || word_at(cursor, 0, "your") {
        // `the amount of mana`, `the number of ...` other than counters, a
        // life total other than the controller's: no typed expansion yet.
        return Err(cursor.fail(
            "`OBJECT's power|toughness`, `the power|toughness of OBJECT` or `your life total`",
        ));
    } else {
        // `its`, `this creature's`, `target creature's`: the genitive object
        // the switch-power-toughness frame reads too.
        cursor.enter("effect.double-characteristic.possessed");
        let operand = super::recognize_possessed_permanent(cursor, context)?;
        let stats = recognize_doubled_stats(cursor)?;
        (operand, stats)
    };
    cursor.enter("effect.double-characteristic.reference");
    let reference = doubled_object_reference(cursor, &operand)?;
    let power = doubled_amount(
        cursor,
        reference,
        stats.doubles_power(),
        SelectorNumericProperty::Power,
    )?;
    let toughness = doubled_amount(
        cursor,
        reference,
        stats.doubles_toughness(),
        SelectorNumericProperty::Toughness,
    )?;
    cursor.enter("effect.double-characteristic.duration");
    let duration =
        super::recognize_chainable_trailing_duration(cursor, context.preposed_duration.as_ref())?;
    cursor.enter("effect.double-characteristic.complete");
    Ok(LocalEffectNode::ModifyStats(TemporaryPowerToughnessNode {
        targets: operand,
        exclude_source_from_first_target: false,
        delta: PowerToughnessDeltaNode { power, toughness },
        keywords: Vec::new(),
        abilities: Vec::new(),
        duration,
    }))
}
