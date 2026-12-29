//! Lowering of the static frame's player subjects and player predicates
//! (CR 604.1, 611.3) into the engine's battlefield-active player modifiers.
//!
//! Each predicate lowers to one primitive on the same player population;
//! a spell or object qualifier is the shared object-predicate lowering. No
//! predicate is approximated: an action without a runtime primitive fails.
use super::super::*;

/// The engine player reference of a static player subject. An attached
/// permanent's controller requires an Aura or Equipment source.
pub(in crate::oracle::canonical) fn lower_static_player_subject(
    cursor: &OracleTokenCursor<'_>,
    subject: StaticPlayerSubjectNode,
    face_type_line: &str,
) -> MachineResult<Value> {
    Ok(match subject {
        StaticPlayerSubjectNode::You => controller(),
        StaticPlayerSubjectNode::Players(players) => lower_player_set_reference(players),
        StaticPlayerSubjectNode::StoredPlayer => stored_player(),
        StaticPlayerSubjectNode::AttachedPermanentController => {
            cursor.require(
                face_type_line
                    .split(|ch: char| !ch.is_alphanumeric())
                    .any(|word| word == "Aura" || word == "Equipment"),
                "an attached permanent's controller on an Aura or Equipment source",
            )?;
            json!({ "kind": "controllerOfAttachedPermanent", "attachment": self_ref() })
        }
    })
}

/// One player predicate as battlefield-active modifiers on `players`.
pub(in crate::oracle::canonical) fn lower_static_player_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    players: &Value,
    predicate: &StaticPlayerPredicateNode,
) -> MachineResult<Vec<Value>> {
    cursor.enter("static.player.lowering");
    Ok(match predicate {
        StaticPlayerPredicateNode::HasKeywords(keywords) => keywords
            .iter()
            .map(|keyword| {
                json!({
                    "kind": match keyword {
                        PlayerKeywordNode::Hexproof => "playerHexproof",
                        PlayerKeywordNode::Shroud => "playerShroud",
                    },
                    "player": players.clone(),
                })
            })
            .collect(),
        StaticPlayerPredicateNode::Prohibited(actions) => actions
            .iter()
            .map(|action| lower_prohibited_player_action(cursor, players, action))
            .collect::<MachineResult<Vec<_>>>()?,
        StaticPlayerPredicateNode::PlayWithHandsRevealed => {
            vec![json!({ "kind": "revealHands", "players": players.clone() })]
        }
        // CR 401.2: each affected player's own top card is public.
        StaticPlayerPredicateNode::PlayWithLibraryTopRevealed => {
            vec![json!({ "kind": "revealLibraryTop", "player": players.clone() })]
        }
        StaticPlayerPredicateNode::MaximumHandSize(HandSizeChangeNode::Set(amount)) => {
            vec![json!({
                "kind": "maximumHandSize", "player": players.clone(), "amount": integer(*amount),
            })]
        }
        StaticPlayerPredicateNode::MaximumHandSize(HandSizeChangeNode::Adjust(amount)) => {
            vec![json!({
                "kind": "modifyMaximumHandSize",
                "player": players.clone(),
                "amount": integer(*amount),
            })]
        }
        StaticPlayerPredicateNode::AdditionalLandPlay { count } => vec![json!({
            "kind": "additionalLandPlay", "player": players.clone(), "count": integer(*count),
        })],
        StaticPlayerPredicateNode::SkipDrawStep => {
            vec![json!({ "kind": "skipDrawStep", "player": players.clone() })]
        }
        // CR 500.11: the affected players' upkeep steps don't happen.
        StaticPlayerPredicateNode::SkipUpkeepStep => {
            vec![json!({ "kind": "skipUpkeepStep", "player": players.clone() })]
        }
        // CR 704.5a: only the life-total loss condition is waived.
        StaticPlayerPredicateNode::NoLifeTotalLoss => {
            vec![json!({ "kind": "noLifeTotalLoss", "player": players.clone() })]
        }
        // CR 500.4, 106.4: the affected players' pools keep these symbols.
        StaticPlayerPredicateNode::RetainUnspentMana { symbols } => vec![json!({
            "kind": "retainUnspentMana", "player": players.clone(), "symbols": symbols,
        })],
        // CR 500.11: the affected players' untap steps don't happen.
        StaticPlayerPredicateNode::SkipUntapStep => {
            vec![json!({ "kind": "skipUntapStep", "player": players.clone() })]
        }
        // CR 307.1: the affected players cast spells only at sorcery timing.
        StaticPlayerPredicateNode::CastOnly(CastTimingNode::SorceryTiming) => {
            vec![json!({ "kind": "castOnlyAtSorceryTiming", "players": players.clone() })]
        }
        // CR 500: the affected players cast spells only during their turns.
        StaticPlayerPredicateNode::CastOnly(CastTimingNode::OwnTurns) => {
            vec![json!({ "kind": "castOnlyDuringOwnTurn", "players": players.clone() })]
        }
    })
}

fn lower_prohibited_player_action(
    cursor: &mut OracleTokenCursor<'_>,
    players: &Value,
    action: &ProhibitedPlayerActionNode,
) -> MachineResult<Value> {
    Ok(match action {
        ProhibitedPlayerActionNode::GainLife => json!({
            "kind": "prohibitPlayerAction", "players": players.clone(), "action": "gainLife",
        }),
        // CR 701.23: no runtime search primitive consults this prohibition
        // yet; the engine reports the unsupported action explicitly.
        ProhibitedPlayerActionNode::SearchLibraries => json!({
            "kind": "prohibitPlayerAction", "players": players.clone(), "action": "searchLibraries",
        }),
        ProhibitedPlayerActionNode::PayLifeForSpellsAndAbilities { mana_abilities } => {
            let mut uses = vec!["castSpell", "activateAbility"];
            if *mana_abilities {
                uses.push("activateManaAbility");
            }
            json!({
                "kind": "prohibitPlayerAction", "players": players.clone(), "action": "payLife",
                "uses": uses,
            })
        }
        ProhibitedPlayerActionNode::PlayLands => json!({
            "kind": "prohibitPlayerAction", "players": players.clone(), "action": "playLand",
        }),
        // CR 305.1, 400.1: only a land played from the named zone.
        ProhibitedPlayerActionNode::PlayLandsFrom(zone) => json!({
            "kind": "prohibitPlayerAction", "players": players.clone(), "action": "playLand",
            "sourceZones": [zone.ir_name()],
        }),
        ProhibitedPlayerActionNode::LoseGame => {
            json!({ "kind": "cantLoseGame", "player": players.clone() })
        }
        // CR 104.2a: a player who can't win doesn't win as the last player.
        ProhibitedPlayerActionNode::WinGame => {
            json!({ "kind": "cantWinGame", "player": players.clone() })
        }
        // CR 121.1: every draw of an affected player is prohibited.
        ProhibitedPlayerActionNode::DrawCards => {
            json!({ "kind": "prohibitDraw", "player": players.clone() })
        }
        ProhibitedPlayerActionNode::CastSpells { spells, window } => {
            let mut modifier = json!({ "kind": "prohibitCast", "players": players.clone() });
            // A bare `spells` lowers to no filter (the whole spell domain).
            if let Some(mut filter) = lower_spell_object_predicate(&spells.predicate) {
                // The acting player of the prohibition is the player who
                // would cast the spell (CR 101.2, 601.2).
                super::numeric::bind_acting_player(
                    &mut filter,
                    &json!({ "kind": "castingPlayer" }),
                );
                modifier["where"] = filter;
            }
            match window {
                None => {}
                Some(CastWindowNode::ControllerTurn) => modifier["duringTurnOf"] = controller(),
                Some(CastWindowNode::Combat) => modifier["duringCombat"] = json!(true),
            }
            modifier
        }
        ProhibitedPlayerActionNode::CastMoreThan { maximum, spells } => {
            let filter = lower_spell_object_predicate(&spells.predicate).unwrap_or(Value::Null);
            cursor.enter("static.player.lowering.cast-quota-filter");
            cursor.require(
                quota_history_filter_supported(&filter),
                "a universal cast-history filter or Boolean filter over recorded types, subtypes, supertypes or names",
            )?;
            json!({
                "kind": "castLimitPerTurn",
                "players": players.clone(),
                "where": filter,
                "maximum": integer(*maximum),
            })
        }
        ProhibitedPlayerActionNode::ActivateAbilities { sources } => {
            cursor.enter("static.player.lowering.activation-sources");
            let sources = cursor.require_value(
                sources.as_ref(),
                "the permanents whose abilities can't be activated (`of OBJECTS`)",
            )?;
            cursor.require(
                sources.predicate.supports_domain(ObjectKind::Permanent),
                "activation sources anchored in the battlefield-permanent domain",
            )?;
            json!({
                "kind": "prohibitActivation",
                "players": players.clone(),
                "abilities": {
                    "kind": "activatedAbilities",
                    "sources": {
                        "kind": "permanents",
                        "where": lower_permanent_object_predicate(&sources.predicate),
                    },
                },
            })
        }
        ProhibitedPlayerActionNode::DrawMoreThan { maximum } => json!({
            "kind": "drawLimitPerTurn", "players": players.clone(), "maximum": integer(*maximum),
        }),
        ProhibitedPlayerActionNode::UntapMoreThan { maximum, objects } => {
            cursor.enter("static.player.lowering.untap-objects");
            cursor.require(
                objects.predicate.supports_domain(ObjectKind::Permanent),
                "untapped objects anchored in the battlefield-permanent domain",
            )?;
            json!({
                "kind": "untapLimitPerUntapStep",
                "players": players.clone(),
                "objects": {
                    "kind": "permanents",
                    "where": lower_permanent_object_predicate(&objects.predicate),
                },
                "maximum": integer(*maximum),
            })
        }
        // The players' own objects can't attack or block (CR 508.1a,
        // 509.1a): the combat restriction marker on the objects they
        // control, the one a `can't attack|block` object subject lowers to.
        ProhibitedPlayerActionNode::CombatWith { block, objects } => {
            cursor.enter("static.player.lowering.combat-objects");
            cursor.require(
                objects.predicate.supports_domain(ObjectKind::Permanent),
                "combatants anchored in the battlefield-permanent domain",
            )?;
            let mut selector = json!({
                "kind": "permanents",
                "where": lower_permanent_object_predicate(&objects.predicate),
            });
            match players["kind"].as_str() {
                Some("controllerOf" | "opponentsOf") => selector["controller"] = players.clone(),
                Some("eachPlayer") => {}
                _ => {
                    return Err(cursor.fail(
                        "a player population a static selector's controller relation names",
                    ));
                }
            }
            let keyword = if *block {
                GrantedKeyword::CantBlock
            } else {
                GrantedKeyword::CantAttack
            };
            json!({
                "kind": "grantKeyword",
                "objects": selector,
                "keyword": keyword.canonical_name(),
            })
        }
    })
}

#[cfg(test)]
#[path = "static_player_predicate_tests.rs"]
mod tests;
