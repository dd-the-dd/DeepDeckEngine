//! Lowering of the player clauses of `player_designation.rs` and
//! `player_action.rs` whose primitive is a player's rules state: a player
//! designation (CR 724, 725), the Ring's temptation (CR 701.54), a skipped
//! turn part (CR 500.11) and a resolved player prohibition (CR 101.2).
//! The acting player is the lowered player subject; a performer is put on
//! the primitive by the sequence.
use super::super::*;

/// `becomes the monarch` / `takes the initiative` / `the Ring tempts you`.
pub(in crate::oracle::canonical) fn lower_player_designation_action(
    action: PlayerDesignationAction,
    player: Value,
) -> Value {
    match action {
        PlayerDesignationAction::Acquire(AcquiredDesignation::Monarch) => {
            json!({ "kind": "becomeMonarch", "player": player })
        }
        PlayerDesignationAction::Acquire(AcquiredDesignation::Initiative) => {
            json!({ "kind": "takeInitiative", "player": player })
        }
        PlayerDesignationAction::RingTemptation => {
            json!({ "kind": "temptWithRing", "player": player })
        }
    }
}

/// `skip your next [N] PART [this turn]`: the next `count` occurrences of
/// the player's `part` do not happen.
pub(in crate::oracle::canonical) fn lower_skip_turn_part(
    skip: SkipTurnPartNode,
    player: Value,
) -> Value {
    json!({
        "kind": "skipTurnPart",
        "player": player,
        "part": skip.part.name(),
        "count": skip.count,
        "thisTurn": skip.this_turn,
    })
}

/// `can't ACTION [or ACTION] LIFETIME`: the shared player action
/// restriction of the resolved acting player (CR 101.2, 611.2a). Bare
/// `spells` prohibit every cast; a qualified spell collection is the
/// restriction's card filter; `gain life` and `play lands` are the shared
/// prohibited-action names of `prohibitPlayerAction`.
pub(in crate::oracle::canonical) fn lower_player_prohibition(
    prohibition: &PlayerProhibition,
    player: Value,
) -> Result<Value, &'static str> {
    let mut cast_spells = false;
    let mut cast_filters = Vec::new();
    let mut actions = Vec::new();
    for action in &prohibition.actions {
        match action {
            ProhibitedPlayerActionNode::CastSpells { spells, .. } => {
                match lower_spell_object_predicate(&spells.predicate) {
                    // Only the whole spell domain widens to every cast; a
                    // qualifier the spell lowering cannot express fails.
                    None if spells.predicate == ObjectPredicate::ObjectKind(ObjectKind::Spell) => {
                        cast_spells = true;
                    }
                    None => return Err("a spell qualifier a cast prohibition can express"),
                    Some(filter) => cast_filters.push(filter),
                }
            }
            ProhibitedPlayerActionNode::GainLife => actions.push("gainLife"),
            ProhibitedPlayerActionNode::PlayLands => actions.push("playLand"),
            _ => return Err("a prohibition a resolved player restriction runs"),
        }
    }
    let duration = match prohibition.duration {
        PlayerProhibitionDuration::ThisTurn => json!({ "kind": "untilEndOfCurrentTurn" }),
        PlayerProhibitionDuration::RestOfGame => json!({ "kind": "restOfGame" }),
        PlayerProhibitionDuration::UntilControllerNextTurn => {
            json!({ "kind": "untilNextTurn", "player": controller() })
        }
    };
    let mut restriction = json!({
        "kind": "restrictPlayerActions",
        "player": player,
        "castSpells": cast_spells,
        "activateAbilities": false,
        "duration": duration,
    });
    if !actions.is_empty() {
        restriction["actions"] = json!(actions);
    }
    if !cast_spells && !cast_filters.is_empty() {
        restriction["castSpellsWhere"] = if cast_filters.len() == 1 {
            cast_filters.remove(0)
        } else {
            json!({ "kind": "or", "operands": cast_filters })
        };
    }
    Ok(restriction)
}

/// A player's own status change: `loses the game` (CR 104.3a), or one
/// `grantPlayerKeyword` per granted keyword with the stated duration
/// (CR 702.11d hexproof, 702.18d shroud). Protection from everything is the
/// shared player protection primitive, until the controller's next turn
/// (CR 702.16k). The failure names the unsupported duration.
pub(in crate::oracle::canonical) fn lower_player_status_action(
    status: &PlayerStatusAction,
    player: Value,
) -> Result<Vec<Value>, &'static str> {
    let grant = match status {
        PlayerStatusAction::LoseGame => {
            return Ok(vec![json!({ "kind": "loseGame", "player": player })]);
        }
        PlayerStatusAction::WinGame => {
            return Ok(vec![json!({ "kind": "winGame", "player": player })]);
        }
        PlayerStatusAction::GainKeywords(grant) => grant,
    };
    let duration = match &grant.duration {
        EffectDurationNode::UntilEndOfCurrentTurn => json!({ "kind": "untilEndOfCurrentTurn" }),
        EffectDurationNode::UntilNextTurn {
            player: LocalPlayerReference::Controller,
        } => json!({ "kind": "untilNextTurn", "player": controller() }),
        _ => return Err("a player keyword duration: until end of turn or until your next turn"),
    };
    grant
        .keywords
        .iter()
        .map(|keyword| {
            Ok(match keyword {
                PlayerGrantedKeyword::Hexproof | PlayerGrantedKeyword::Shroud => json!({
                    "kind": "grantPlayerKeyword",
                    "player": player.clone(),
                    "keyword": if *keyword == PlayerGrantedKeyword::Hexproof {
                        "hexproof"
                    } else {
                        "shroud"
                    },
                    "duration": duration.clone(),
                }),
                // CR 702.11d: the player can't be the target of spells or
                // abilities with a quality its opponents control.
                PlayerGrantedKeyword::HexproofFrom(qualities) => json!({
                    "kind": "grantPlayerKeyword",
                    "player": player.clone(),
                    "keyword": "hexproofFrom",
                    "from": lower_player_keyword_qualities(qualities)?,
                    "duration": duration.clone(),
                }),
                PlayerGrantedKeyword::ProtectionFromEverything => json!({
                    "kind": "grantPlayerProtection",
                    "player": player.clone(),
                    "from": ["everything"],
                    "duration": duration.clone(),
                }),
            })
        })
        .collect()
}

/// The qualities of a player's keyword: the shared protection-quality
/// lowering, read about the source of a spell or ability (CR 702.11d). A
/// player has no colors, so `each of its colors` names nothing; a quality
/// chosen as the effect resolves needs a choice this player grant does not
/// make; a source-kind quality is never a hexproof quality.
fn lower_player_keyword_qualities(qualities: &[ProtectionQuality]) -> Result<Value, &'static str> {
    if qualities.iter().any(|quality| {
        matches!(
            quality,
            ProtectionQuality::ResolutionColorChoice { .. }
                | ProtectionQuality::ProtectedObjectColors
                | ProtectionQuality::ChosenPlayer
                | ProtectionQuality::SourceInDomain { .. }
        )
    }) {
        return Err(
            "a player keyword quality read about the source alone (a color, a card type or a characteristic)",
        );
    }
    Ok(Value::Array(lower_protection_qualities(qualities)))
}

/// `distribute N counters among TARGETS` (CR 601.2d): the division of the
/// one declared target slot `objects` names, announced with the targets
/// (each at least one), then the counters each target receives.
pub(in crate::oracle::canonical) fn lower_divided_counters(
    objects: &[Value],
    counter: &str,
    amount: Value,
) -> Option<(Value, Value)> {
    let [object] = objects else {
        return None;
    };
    let targets = object["id"].as_str()?;
    let division = format!("{targets}:division");
    Some((
        json!({
            "kind": "divideQuantityAmongTargets",
            "id": division,
            "targetsDecisionId": targets,
            "quantity": amount,
            "minimumPerTarget": 1,
        }),
        json!({
            "kind": "putDividedCounters",
            "targetsDecisionId": targets,
            "divisionDecisionId": division,
            "counter": counter,
        }),
    ))
}

#[cfg(test)]
#[path = "event_language_residuals_tests.rs"]
mod event_language_residuals_tests;
