//! Lowering of the land mana replacement (CR 106.8, 614.1a): one static
//! modifier, held by a permanent's static ability or installed by a
//! resolving program for its lifetime (CR 611.2a).
//!
//! ```text
//! { kind: replaceLandManaType, tapper: "anyPlayer" | PLAYER,
//!   objects: STATIC_SELECTOR, mana: { kind: "type", symbol } | { kind: "chosenColor" },
//!   quantity: "unchanged" | "one", minimumAmount?: N }
//! ```

use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn lower_land_mana_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    node: &LandManaReplacementNode,
) -> MachineResult<Value> {
    cursor.enter("lower.land-mana.objects");
    let objects = lower_static_permanent_query(cursor, &node.lands)?;
    let tapper = match node.tapper {
        LandManaTapperNode::AnyPlayer => json!("anyPlayer"),
        LandManaTapperNode::Controller => controller(),
    };
    let mana = match node.produced {
        ReplacementManaNode::OfType(mana_type) => {
            json!({ "kind": "type", "symbol": mana_type.ir_symbol() })
        }
        ReplacementManaNode::ChosenColor => json!({ "kind": "chosenColor" }),
    };
    let mut modifier = json!({
        "kind": "replaceLandManaType",
        "tapper": tapper,
        "objects": objects,
        "mana": mana,
        "quantity": if node.one_mana { "one" } else { "unchanged" },
    });
    // `tapped for N or more mana`: only such a production is replaced.
    if let Some(minimum) = node.minimum_amount {
        modifier["minimumAmount"] = json!(minimum);
    }
    Ok(modifier)
}

/// The created-rule duration of a land mana replacement.
pub(in crate::oracle::canonical) fn lower_created_land_mana_duration(
    cursor: &mut OracleTokenCursor<'_>,
    lifetime: Option<CreatedRuleLifetime>,
) -> MachineResult<Value> {
    cursor.enter("lower.created-land-mana.lifetime");
    match lifetime {
        Some(CreatedRuleLifetime::ThisTurn) => Ok(json!({ "kind": "untilEndOfCurrentTurn" })),
        Some(CreatedRuleLifetime::UntilYourNextTurn) => {
            Ok(json!({ "kind": "untilNextTurn", "player": controller() }))
        }
        Some(
            CreatedRuleLifetime::RestOfGame
            | CreatedRuleLifetime::UntilYourNextUpkeep
            | CreatedRuleLifetime::Unstated,
        ) => Err(cursor
            .fail("a created land mana replacement lasting this turn or until your next turn")),
        None => {
            Err(cursor
                .fail("a created land mana replacement with a lifetime (`Until end of turn,`)"))
        }
    }
}

/// The static form on a permanent: `If a land is tapped for mana, it
/// produces {B} instead of any other type.` A preposed lifetime belongs to a
/// resolving program and is not claimed here.
pub(in crate::oracle::canonical) fn try_parse_static_land_mana_replacement(
    input: &AbilityInput<'_>,
) -> ReplacementFrameAttempt {
    if !type_line_has_permanent_card_type(input.face_type_line) {
        return ReplacementFrameAttempt::NotClaimed;
    }
    let mut cursor = OracleTokenCursor::new("static-land-mana-replacement", input.tokens);
    if !land_mana_replacement_starts_at(&cursor, 0) {
        return ReplacementFrameAttempt::NotClaimed;
    }
    let lowered = match try_recognize_mana_multiplication(&mut cursor) {
        Ok(Some(factor)) => cursor.finish().map(|()| {
            json!({
                "kind": "multiplyManaProduction",
                "player": controller(),
                "factor": factor,
            })
        }),
        Ok(None) => recognize_land_mana_replacement(&mut cursor).and_then(|node| {
            cursor.finish()?;
            lower_land_mana_replacement(&mut cursor, &node)
        }),
        Err(failure) => Err(failure),
    };
    match lowered {
        Ok(modifier) => ReplacementFrameAttempt::Parsed(draft(
            json!({
                "kind": "staticAbility",
                "source": self_ref(),
                "activeWhile": active_while_battlefield(),
                "modifiers": [modifier],
            }),
            &[
                "Read the tapping player and the lands with the shared object query",
                "Read the produced mana type and whether the amount is replaced",
                "Replace each matching land's mana production while the source is on the battlefield",
            ],
        )),
        Err(failure) => ReplacementFrameAttempt::Committed(failure),
    }
}
