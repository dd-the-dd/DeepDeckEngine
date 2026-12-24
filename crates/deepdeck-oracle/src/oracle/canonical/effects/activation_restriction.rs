//! Lowers activation and cast restrictions (CR 601.3, 602.5) into ability
//! metadata: one condition evaluated when the player would activate or cast,
//! one count limit, the activating players and the labeling keyword's class.
//! Nothing here is an effect; the effect program is never touched.
use super::super::*;

/// The legality condition of a restriction node, if it has one. `your`
/// names the would-be controller (CR 109.5), which the engine evaluates
/// with the acting player.
pub(in crate::oracle::canonical) fn lower_restriction_condition(
    restrictions: &ActivationRestrictionsNode,
) -> Option<Value> {
    let mut operands = Vec::new();
    let sorcery = restrictions.timing == Some(ActivationTiming::Sorcery);
    if sorcery {
        operands.push(json!({ "kind": "sorceryTiming" }));
    }
    if let Some(window) = restrictions.window {
        match window.owner {
            // Sorcery timing already implies the acting player's turn (CR 307.1).
            Some(WindowTurnOwner::AbilityPlayer) if sorcery => {}
            Some(WindowTurnOwner::AbilityPlayer) => {
                // An any-player activation names the activator, who need
                // not control the source (CR 602.2).
                let player = if restrictions.any_player {
                    json!({ "kind": "abilityController" })
                } else {
                    controller()
                };
                operands.push(json!({ "kind": "duringControllerTurn", "player": player }));
            }
            Some(WindowTurnOwner::Opponent) => operands.push(json!({ "kind": "notYourTurn" })),
            None => {}
        }
        if !window.steps.is_every() {
            operands.push(json!({
                "kind": "duringSteps",
                "steps": window.steps.steps().map(WindowStep::engine_name).collect::<Vec<_>>(),
            }));
        }
    }
    if restrictions.opponents_only {
        // CR 602.2, 102.2: the activating player must be an opponent of the
        // controller of the object whose ability it is.
        operands.push(json!({
            "kind": "playerIsOpponentOf",
            "player": { "kind": "abilityController" },
            "of": { "kind": "controllerOfObject", "object": self_ref() },
        }));
    }
    if let Some(condition) = &restrictions.condition {
        operands.push(match condition {
            RestrictionCondition::Shared(condition) => lower_condition(condition),
            RestrictionCondition::SourceAttackedThisTurn => json!({
                "kind": "objectMatchesFilter",
                "object": self_ref(),
                "where": { "kind": "attackedThisTurn" },
            }),
            RestrictionCondition::AbilityPlayerAttacked => {
                json!({ "kind": "controllerIsBeingAttacked" })
            }
            // Also the ability's `activationZone` (below); as a legality
            // condition it states the same zone of the source.
            RestrictionCondition::SourceZone(zone) => json!({
                "kind": "objectInZone",
                "object": self_ref(),
                "zones": zone.activation_zone().into_iter().collect::<Vec<_>>(),
            }),
        });
    }
    match operands.len() {
        0 => None,
        1 => operands.pop(),
        _ => Some(and(operands)),
    }
}

/// Restrictions belong to the activated ability itself, so they are applied
/// to the lowered rule rather than to any effect (CR 602.5b, 602.5d).
pub(in crate::oracle::canonical) fn lower_activation_restrictions(
    cursor: &mut OracleTokenCursor<'_>,
    rule: &mut Value,
    restrictions: &ActivationRestrictionsNode,
) -> MachineResult<()> {
    let activated = rule["kind"] == "activatedAbility";
    cursor.enter("activation.restriction.lowering");
    if let Some(condition) = lower_restriction_condition(restrictions) {
        rule["activationCondition"] = match rule.get("activationCondition").cloned() {
            Some(existing) if !existing.is_null() => and(vec![existing, condition]),
            _ => condition,
        };
    }
    if let Some(RestrictionCondition::SourceZone(zone)) = &restrictions.condition {
        // CR 113.6, 602.5b: the restriction states where the ability
        // functions; the ability is offered only from that zone.
        cursor.enter("activation.restriction.zone-of-function");
        let zone = cursor.require_value(
            zone.activation_zone(),
            "an activation zone the runtime offers (a graveyard)",
        )?;
        cursor.require(
            activated
                && rule
                    .get("activationZone")
                    .is_none_or(|existing| existing.is_null() || existing.as_str() == Some(zone)),
            "a non-mana activated ability whose costs require no other zone",
        )?;
        rule["activationZone"] = json!(zone);
    }
    let id = restrictions
        .keyword
        .map_or("activationRestriction", ActivationKeyword::ability_class);
    if let Some(limit) = restrictions.limit {
        rule["activationLimit"] = match limit {
            ActivationCountLimit::PerTurn(1) => json!({ "kind": "oncePerTurn", "id": id }),
            ActivationCountLimit::PerTurn(maximum) => {
                json!({ "kind": "timesPerTurn", "maximum": maximum, "id": id })
            }
            ActivationCountLimit::PerObject => {
                json!({ "kind": "oncePerGameObjectAbility", "id": id })
            }
        };
    }
    if let Some(mana_type) = restrictions.x_mana {
        // CR 107.3: only an activation cost with {X} has units to restrict.
        cursor.enter("activation.restriction.x-mana");
        let pays_x = rule["costs"].as_array().into_iter().flatten().any(|cost| {
            cost["kind"] == "payMana"
                && cost["manaCost"]
                    .as_str()
                    .is_some_and(|mana| mana.contains("{X}"))
        });
        cursor.require(
            pays_x,
            "an {X} in the activation cost whose units the restriction pays (CR 107.3)",
        )?;
        rule["xManaRestriction"] = json!({
            "mana": mana_type.ir_symbol(),
            "amount": {"kind": "decisionResult", "decisionId": "xValue"},
        });
    }
    if restrictions.any_player {
        // The mana-ability executors only offer the controller's sources.
        cursor.require(
            activated,
            "a non-mana activated ability for an any-player activation",
        )?;
        rule["anyPlayerMayActivate"] = json!(true);
    }
    if let Some(keyword) = restrictions.keyword {
        cursor.require(
            activated,
            "a non-mana activated ability for its labeling keyword",
        )?;
        rule["abilityClass"] = json!(keyword.ability_class());
        match keyword {
            ActivationKeyword::PowerUp => {
                // CR 702.193a-b: reduced by this permanent's mana cost if it
                // entered this turn.
                let mut modifiers = rule
                    .get("activationCostModifiers")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                modifiers.push(json!({
                    "kind": "reduceManaCost",
                    "amount": { "kind": "manaCostOf", "object": self_ref() },
                    "condition": { "kind": "sourceFlagSet", "flag": "enteredThisTurn" },
                }));
                rule["activationCostModifiers"] = json!(modifiers);
            }
            ActivationKeyword::Forecast => {
                // CR 702.57a: activated only from its owner's hand.
                cursor.require(
                    rule.get("activationZone")
                        .is_none_or(|zone| zone.is_null() || zone.as_str() == Some("hand")),
                    "a forecast ability whose costs do not require another zone",
                )?;
                rule["activationZone"] = json!("hand");
            }
            ActivationKeyword::Boast | ActivationKeyword::Exhaust => {}
        }
    }
    Ok(())
}

/// Claims a whole ability that is a spell's cast restriction. A rules-free
/// label (`Tragic Backstory —`) was already removed by the ability boundary.
pub(in crate::oracle::canonical) fn claims_spell_cast_restriction_family(
    input: &crate::oracle::syntax::AbilityInput<'_>,
) -> bool {
    let cursor = OracleTokenCursor::new("spell-cast-restriction", input.tokens);
    spell_cast_restriction_starts(&cursor)
        || x_mana_restriction_starts(&cursor)
        || cast_mana_prohibition_starts(&cursor)
}

/// `You can't spend mana to cast this spell.`: a static ability of the spell,
/// functioning while it is cast. Its total cost is unchanged (CR 601.2f); only
/// payments that are not mana (convoke, delve, improvise, life) may pay it.
fn parse_spell_mana_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    recognize_cast_mana_prohibition(cursor)?;
    cursor.enter("cast-restriction.mana-prohibition.terminator");
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": {
                "kind": "inZone",
                "object": self_ref(),
                "zone": { "kind": "stackOrCast" },
            },
            "modifiers": [{
                "kind": "prohibitManaPayment",
                "object": self_ref(),
            }],
        }),
        &[
            "Read the mana prohibition with the shared spending vocabulary",
            "Keep mana out of the payment of the spell's own cost (CR 601.2g-h)",
        ],
    ))
}

/// `Spend only TYPE mana on X.` as an ability of its own (CR 107.3, 601.2g):
/// a static ability of the spell, functioning while it is cast, that pays
/// each X unit of its cost with that mana type. It reads the X of that cast;
/// the card's binding validation rejects a face without {X}.
fn parse_spell_x_mana_restriction(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mana_type = recognize_x_mana_restriction(cursor)?;
    cursor.enter("cast-restriction.x-mana.terminator");
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": {
                "kind": "inZone",
                "object": self_ref(),
                "zone": { "kind": "stackOrCast" },
            },
            "modifiers": [{
                "kind": "restrictXManaType",
                "mana": mana_type.ir_symbol(),
                "amount": { "kind": "decisionResult", "decisionId": "xValue" },
            }],
        }),
        &[
            "Read the restricted mana type with the shared spending vocabulary",
            "Pay each X unit of the spell's own cost with that type (CR 107.3)",
        ],
    ))
}

/// `Cast this spell only CLAUSES.` lowers to a static ability of the card
/// that functions while it is being cast (CR 601.3, 604.1): the engine offers
/// the cast only when its condition holds for the casting player.
pub(in crate::oracle::canonical) fn parse_spell_cast_restriction(
    input: &crate::oracle::syntax::AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("spell-cast-restriction", input.tokens);
    if x_mana_restriction_starts(&cursor) {
        return parse_spell_x_mana_restriction(&mut cursor);
    }
    if cast_mana_prohibition_starts(&cursor) {
        return parse_spell_mana_prohibition(&mut cursor);
    }
    let restrictions = recognize_spell_cast_restriction(&mut cursor)?;
    cursor.enter("cast-restriction.lowering");
    let condition = cursor.require_value(
        lower_restriction_condition(&restrictions),
        "a cast restriction with a legality condition",
    )?;
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": {
                "kind": "inZone",
                "object": self_ref(),
                "zone": { "kind": "stackOrCast" },
            },
            "modifiers": [{
                "kind": "castOnlyIf",
                "object": self_ref(),
                "condition": condition,
            }],
        }),
        &[
            "Read `Cast this spell only` with the shared restriction clause grammar",
            "Read turn windows with the shared turn-window grammar",
            "Lower one cast-legality condition of the spell itself (CR 601.3)",
        ],
    ))
}
