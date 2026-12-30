//! Lowering of event replacements read after `would` (CR 614.1a).
//!
//! A replaced draw whose program is `draw N cards` is the static draw-count
//! replacement of the shared runtime: each replaced draw becomes N draws,
//! excepting the first draw of the controller's draw step when stated. A
//! skipped draw is the shared `replaceDraw` modifier: the draw does not
//! happen and the lowered instruction program is performed instead. A
//! source entry replaced by a cost is the source's own entry replacement:
//! the cost is the shared resolution cost, and an unpaid cost sends the
//! source to its owner's graveyard instead (CR 614.1c, 614.12).
use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn try_parse_event_replacement(
    input: &AbilityInput<'_>,
) -> ReplacementFrameAttempt {
    let mut cursor = OracleTokenCursor::new("event-replacement", input.tokens);
    // `If this land would enter`: the source's own name or noun.
    cursor.replace_source_names(Some(input.name_links.into()));
    let node = match try_recognize_event_replacement(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    ) {
        ChildOutcome::Matched(node) => node,
        ChildOutcome::Committed(failure) => return ReplacementFrameAttempt::Committed(failure),
        ChildOutcome::NoMatch(_) => return try_parse_created_replacement_spell(input),
    };
    match lower_event_replacement(&mut cursor, input, &node) {
        Ok(draft) => ReplacementFrameAttempt::Parsed(draft),
        Err(failure) => ReplacementFrameAttempt::Committed(failure),
    }
}

fn lower_event_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    node: &EventReplacementNode,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("replacement.event.validation");
    cursor.require(
        type_line_has_permanent_card_type(input.face_type_line),
        "a permanent source face for a battlefield-active replacement",
    )?;
    cursor.require(
        !node.next_time_only,
        "a static replacement applying to every such event",
    )?;
    if let (ReplacedEventNode::SourceEntry, ReplacementProgramNode::EntryCost { cost, optional }) =
        (&node.event, &node.program)
    {
        let cost = lower_resolution_cost(cost).map_err(|expected| {
            cursor.enter("replacement.event.entry-cost");
            cursor.fail(expected)
        })?;
        return Ok(lower_source_entry_cost(cost, *optional));
    }
    let modifier = match (&node.event, &node.program) {
        (
            ReplacedEventNode::Draw {
                player,
                except_first_in_draw_step,
            },
            ReplacementProgramNode::Draw { count },
        ) => {
            cursor.require(
                *player == ReplacedEventPlayer::Controller,
                "the ability controller's draws",
            )?;
            json!({
                "kind": "increaseEachDrawCount",
                "player": controller(),
                "amount": count - 1,
                "exceptFirstInDrawStep": except_first_in_draw_step,
            })
        }
        // CR 614.1a: the controller's draw event of one or more cards draws
        // that many plus N instead, once for the whole event.
        (
            ReplacedEventNode::DrawOneOrMore { player },
            ReplacementProgramNode::DrawThatManyPlus { additional },
        ) => {
            cursor.require(
                *player == ReplacedEventPlayer::Controller,
                "the ability controller's draws",
            )?;
            json!({
                "kind": "increaseDrawReplacementCount",
                "player": controller(),
                "amount": additional,
            })
        }
        // CR 500.4: the unspent mana of the controller's pool is kept as
        // one type instead of emptying.
        (
            ReplacedEventNode::LoseUnspentMana { player },
            ReplacementProgramNode::ManaBecomes { symbol },
        ) => {
            cursor.require(
                *player == LocalPlayerReference::Controller,
                "the ability controller's unspent mana",
            )?;
            json!({
                "kind": "convertUnspentMana",
                "player": controller(),
                "to": symbol,
            })
        }
        // CR 614.1a, 614.10: the draw does not happen; the program is
        // performed instead, with the drawing player as `that player`.
        (
            ReplacedEventNode::Draw {
                player,
                except_first_in_draw_step,
            },
            ReplacementProgramNode::SkipDraw,
        ) => {
            let mut modifier = json!({
                "kind": "replaceDraw",
                "player": lower_replaced_event_player(cursor, *player)?,
                "exceptFirstInDrawStep": except_first_in_draw_step,
                "effects": lower_replacement_body(cursor, node.body.as_ref())?,
            });
            // `you may ... instead`: the controller chooses as the draw
            // would happen (CR 614.1a).
            if node.optional {
                modifier["optional"] = json!(true);
            }
            modifier
        }
        // CR 614.1a, 104.3: the player doesn't lose the game; the program
        // is performed instead, with that player as `that player`.
        (ReplacedEventNode::LoseGame { player }, ReplacementProgramNode::PerformInstead) => {
            lower_player_event_replacement(cursor, "loseGame", *player, node)?
        }
        // CR 614.10: the controller's turn is skipped; the program is the
        // first thing of the next turn taken (CR 614.10b).
        (ReplacedEventNode::BeginTurn, ReplacementProgramNode::PerformInstead) => {
            lower_player_event_replacement(
                cursor,
                "beginTurn",
                ReplacedEventPlayer::Controller,
                node,
            )?
        }
        _ => {
            return Err(cursor.fail("a replacement program that applies to the replaced event"));
        }
    };
    let mut rule = json!({
        "kind": "staticAbility",
        "source": self_ref(),
        "activeWhile": active_while_battlefield(),
        "modifiers": [modifier],
    });
    // `while CONDITION`: the replacement applies only while the shared
    // condition holds, as the event would happen (CR 614.1a, 611.3a).
    if let Some(condition) = &node.condition {
        rule["condition"] = lower_condition(condition);
    }
    Ok(draft(
        rule,
        &[
            "Recognize the replaced event with the shared subject and verb lexicon",
            "Read the replacement program performed instead",
            "Install one battlefield-active event replacement modifier",
        ],
    ))
}

/// `replacePlayerEvent`: the player event of `event` does not happen for a
/// player the pattern admits; the instruction program is performed instead
/// (CR 614.1a). The program declares no targets (CR 115.1).
fn lower_player_event_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    event: &str,
    player: ReplacedEventPlayer,
    node: &EventReplacementNode,
) -> MachineResult<Value> {
    let mut modifier = json!({
        "kind": "replacePlayerEvent",
        "event": { "kind": event },
        "player": lower_replaced_event_player(cursor, player)?,
        "effects": lower_replacement_body(cursor, node.body.as_ref())?,
    });
    if node.optional {
        modifier["optional"] = json!(true);
    }
    Ok(modifier)
}

/// The player pattern of a static replaced event. A target player is
/// declared only by a resolving spell that creates the replacement.
fn lower_replaced_event_player(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<Value> {
    cursor.enter("replacement.event.player");
    match player {
        ReplacedEventPlayer::Controller => Ok(controller()),
        ReplacedEventPlayer::Opponent => Ok(json!({
            "kind": "opponentsOf",
            "player": controller(),
        })),
        ReplacedEventPlayer::Any => Ok(json!({ "kind": "eachPlayer" })),
        ReplacedEventPlayer::Target => {
            Err(cursor.fail("a replaced event's player that a static ability can name"))
        }
    }
}

/// The instruction program performed instead of a skipped draw; an empty
/// program when the replacement only skips it. The program declares no
/// targets: nothing is put on the stack (CR 614.1a, 115.1).
fn lower_replacement_body(
    cursor: &mut OracleTokenCursor<'_>,
    body: Option<&EffectProgramNode>,
) -> MachineResult<Vec<Value>> {
    let Some(body) = body else {
        return Ok(Vec::new());
    };
    cursor.enter("replacement.program.body.lowering");
    let lowered = lower_effect_program(cursor, body)?;
    cursor.require(
        lowered.decisions.is_empty(),
        "a replacement program without targets or declarations of its own",
    )?;
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one instruction performed instead",
    )?;
    Ok(lowered.effects)
}

/// `[you may] COST instead. If you do, put SOURCE onto the battlefield. If
/// you don't, put it into its owner's graveyard.` (CR 614.1c, 614.12): the
/// entry decision pays the shared resolution cost, and the unpaid outcome
/// replaces the entry with the owner's graveyard.
fn lower_source_entry_cost(cost: Value, optional: bool) -> CanonicalRuleDraft {
    let decision = "entryCost";
    draft(
        json!({
            "kind": "replacementEffect",
            "source": self_ref(),
            "event": { "kind": "wouldEnterBattlefield", "object": self_ref() },
            "decisions": [{
                "id": decision,
                "kind": "payEntryCost",
                "cost": cost,
                "optional": optional,
            }],
            "replacement": [{
                "kind": "conditional",
                "condition": {
                    "kind": "costWasPaid",
                    "decisionId": decision,
                    "value": false,
                },
                "then": [{ "kind": "replaceEntryDestination", "destination": "graveyard" }],
                "else": [],
            }],
        }),
        &[
            "Recognize the source's own entry as the replaced event",
            "Read the shared resolution cost paid instead",
            "Replace an unpaid entry with the owner's graveyard",
        ],
    )
}

/// A spell ability that is one replacement-creating sentence (`If a card
/// would be put into your graveyard from anywhere this turn, exile that
/// card instead.`, CR 611.2a, 614.1a): the spell creates the replacement
/// when it resolves.
fn try_parse_created_replacement_spell(input: &AbilityInput<'_>) -> ReplacementFrameAttempt {
    if !spell_face(input.face_type_line) {
        return ReplacementFrameAttempt::NotClaimed;
    }
    let mut cursor = OracleTokenCursor::new("created-replacement-spell", input.tokens);
    cursor.replace_source_names(Some(input.name_links.into()));
    let node = match try_recognize_created_replacement_sentence(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    ) {
        ChildOutcome::Matched(node) => node,
        ChildOutcome::Committed(failure) => return ReplacementFrameAttempt::Committed(failure),
        ChildOutcome::NoMatch(_) => return ReplacementFrameAttempt::NotClaimed,
    };
    let lowered = cursor.finish().and_then(|()| {
        cursor.enter("created-replacement-spell.lowering");
        lower_created_replacement_step(&mut cursor, &node)
    });
    match lowered {
        Ok(lowered) => {
            let mut rule = json!({
                "kind": "spellAbility",
                "source": self_ref(),
                "effects": lowered.effects,
            });
            // `if target player would draw`: the spell declares the player
            // the replacement it creates names (CR 115.1, 611.2a).
            if !lowered.decisions.is_empty() {
                rule["declaration"] = json!({
                    "kind": "castingDeclaration",
                    "decisions": lowered.decisions,
                });
            }
            ReplacementFrameAttempt::Parsed(draft(
                rule,
                &[
                    "Read one sentence creating a replacement with the shared frames",
                    "Install the replacement when the spell resolves, through this turn",
                ],
            ))
        }
        Err(failure) => ReplacementFrameAttempt::Committed(failure),
    }
}

#[cfg(test)]
#[path = "replacement_event_tests.rs"]
mod tests;

/// One program step creating a replacement (CR 611.2a, 614.1a): its one
/// install instruction, without declarations.
pub(in crate::oracle::canonical) fn lower_created_replacement_step(
    cursor: &mut OracleTokenCursor<'_>,
    replacement: &CreatedReplacementRuleNode,
) -> MachineResult<LoweredEffectSequence> {
    let effect = match replacement {
        CreatedReplacementRuleNode::Draw {
            replacement,
            lifetime,
        } => return lower_created_draw_replacement(cursor, replacement, *lifetime),
        CreatedReplacementRuleNode::Departure(node) => {
            lower_created_departure_replacement(cursor, node)?
        }
        CreatedReplacementRuleNode::Quantity {
            replacement,
            lifetime,
        } => {
            cursor.enter("lower.created-quantity-replacement.lifetime");
            cursor.require(
                *lifetime == Some(CreatedRuleLifetime::ThisTurn),
                "a created quantity replacement lasting this turn (`Until end of turn,`)",
            )?;
            json!({
                "kind": "installQuantityReplacement",
                "program": lower_quantity_replacement_program(cursor, replacement.clone())?,
                "duration": { "kind": "untilEndOfCurrentTurn" },
            })
        }
        CreatedReplacementRuleNode::LandMana {
            replacement,
            lifetime,
        } => json!({
            "kind": "installTemporaryStaticModifiers",
            "modifiers": [lower_land_mana_replacement(cursor, replacement)?],
            "duration": lower_created_land_mana_duration(cursor, *lifetime)?,
        }),
        CreatedReplacementRuleNode::Damage(replacement) => json!({
            "kind": "installDamageReplacement",
            "program": lower_damage_replacement(cursor, replacement)?,
            "duration": { "kind": "untilEndOfCurrentTurn" },
        }),
        // The static uncast-entry modifier, installed as a created
        // continuous effect for the replacement's lifetime (CR 611.2a).
        CreatedReplacementRuleNode::UncastEntry {
            replacement,
            lifetime,
        } => {
            cursor.enter("lower.created-entry-replacement.lifetime");
            cursor.require(
                *lifetime == Some(CreatedRuleLifetime::ThisTurn),
                "a created entry replacement lasting this turn (`Until end of turn,`)",
            )?;
            cursor.enter("lower.created-entry-replacement.status");
            cursor.require(
                replacement.condition.status == ObjectCastStatus::NotCast
                    && replacement.replacement.destination == ReplacementDestination::Exile,
                "an uncast entering object exiled instead",
            )?;
            json!({
                "kind": "installTemporaryStaticModifiers",
                "modifiers": [{
                    "kind": "prohibitUncastBattlefieldEntry",
                    "where": lower_permanent_object_predicate(&replacement.event.object),
                    "destination": "exile",
                }],
                "duration": { "kind": "untilEndOfCurrentTurn" },
            })
        }
    };
    Ok(LoweredEffectSequence {
        decisions: Vec::new(),
        effects: vec![effect],
    })
}

/// `Until end of turn, if PLAYER would draw a card, instead ...` (CR 611.2a,
/// 614.1a): the static replaced-draw modifier, installed by the resolving
/// program for this turn. A `target player` is declared by the program and
/// fixed when the replacement is created.
fn lower_created_draw_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    replacement: &EventReplacementNode,
    lifetime: Option<CreatedRuleLifetime>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.created-draw-replacement.lifetime");
    cursor.require(
        lifetime == Some(CreatedRuleLifetime::ThisTurn),
        "a created draw replacement lasting this turn (`Until end of turn,`)",
    )?;
    cursor.enter("lower.created-draw-replacement.program");
    if let (ReplacedEventNode::LoseGame { player }, ReplacementProgramNode::PerformInstead) =
        (&replacement.event, &replacement.program)
    {
        // The created player-event replacement (CR 611.2a, 614.1a).
        let mut install = json!({
            "kind": "installPlayerEventReplacement",
            "event": { "kind": "loseGame" },
            "player": lower_replaced_event_player(cursor, *player)?,
            "effects": lower_replacement_body(cursor, replacement.body.as_ref())?,
            "duration": { "kind": "untilEndOfCurrentTurn" },
        });
        if replacement.optional {
            install["optional"] = json!(true);
        }
        if replacement.next_time_only {
            install["nextTimeOnly"] = json!(true);
        }
        return Ok(LoweredEffectSequence {
            decisions: Vec::new(),
            effects: vec![install],
        });
    }
    let (
        ReplacedEventNode::Draw {
            player,
            except_first_in_draw_step,
        },
        ReplacementProgramNode::SkipDraw,
    ) = (&replacement.event, &replacement.program)
    else {
        return Err(cursor.fail("a skipped draw and the program performed instead"));
    };
    let mut decisions = Vec::new();
    let player = if *player == ReplacedEventPlayer::Target {
        let id = "targetPlayer";
        decisions.push(target_decision(id, json!({ "kind": "players" }), 1, 1));
        chosen_target(id)
    } else {
        lower_replaced_event_player(cursor, *player)?
    };
    let effects = lower_replacement_body(cursor, replacement.body.as_ref())?;
    let mut install = json!({
        "kind": "installDrawReplacement",
        "player": player,
        "exceptFirstInDrawStep": except_first_in_draw_step,
        "effects": effects,
        "duration": { "kind": "untilEndOfCurrentTurn" },
    });
    // `you may ... instead` (CR 614.1a) and `the next time` (used up by
    // the one draw it replaces).
    if replacement.optional {
        install["optional"] = json!(true);
    }
    if replacement.next_time_only {
        install["nextTimeOnly"] = json!(true);
    }
    Ok(LoweredEffectSequence {
        decisions,
        effects: vec![install],
    })
}
