use super::super::*;

pub(in crate::engine) fn permanent_attacks_event_supported(event: &Value) -> bool {
    value_kind(event) == Some("permanentAttacks")
        && card_filter_supported(&event["attacker"])
        && attack_defender_predicate_supported(&event["defender"])
}

pub(in crate::engine) fn triggered_event_supported(event: &Value) -> bool {
    if !entry_observation::entry_state_supported(event) {
        return false;
    }
    if let Some(supported) = observed_state_events::observed_state_event_supported(event) {
        return supported;
    }
    // CR 108.4: a created trigger's loss of control of its followed object.
    if let Some(supported) = created_trigger_sites::control_lost_event_supported(event) {
        return supported;
    }
    if let Some(supported) = command_zone::command_zone_event_supported(event) {
        return supported;
    }
    if let Some(supported) = player_event_matchers::player_outcome_event_supported(event) {
        return supported;
    }
    if let Some(supported) = player_action_events::player_milestone_event_supported(event) {
        return supported;
    }
    if let Some(supported) = event_model::designation_gained_event_supported(event) {
        return supported;
    }
    if !event_model::member_event_condition_supported(event) {
        return false;
    }
    if let Some(supported) = event_model::turned_face_up_event_supported(event) {
        return supported;
    }
    if let Some(supported) = event_model::became_untapped_event_supported(event) {
        return supported;
    }
    if let Some(supported) = event_model::controlled_creature_state_event_supported(event) {
        return supported;
    }
    // Keyword actions named by a keyword ability (exploit, CR 702.110b).
    if let Some(supported) = keyword_actions::keyword_action_event_supported(event) {
        return supported;
    }
    // Combat events are patterns of the generic event model.
    if let Some(supported) = event_model::combat_event_supported(event) {
        return supported;
    }
    if let Some(supported) = damage_events::damage_event_supported(event) {
        return supported;
    }
    if let Some(supported) = zone_change_events::zone_change_event_supported(event) {
        return supported;
    }
    match value_kind(event) {
        Some("cardPlotted" | "reflexiveTriggerCreated") => {
            value_kind(&event["object"]) == Some("self")
        }
        Some("landPlayed" | "landPlayedFromExile") => {
            player_reference_supported(&event["player"])
                && event.get("excludeSource").is_none_or(Value::is_boolean)
        }
        Some("oneOf") => event["events"].as_array().is_some_and(|events| {
            !events.is_empty() && events.iter().all(triggered_event_supported)
        }),
        Some("sagaChapterReached") => {
            value_kind(&event["object"]) == Some("self")
                && event["chapters"].as_array().is_some_and(|chapters| {
                    !chapters.is_empty()
                        && chapters
                            .iter()
                            .all(|chapter| integer_value(chapter).is_some_and(|value| value > 0))
                })
        }
        Some("sagaFinalChapterAbilityResolved") => {
            player_reference_supported(&event["player"]) && card_filter_supported(&event["where"])
        }
        Some("selfDiscarded") => player_event_matchers::self_discard_event_supported(event),
        Some("turnedFaceUp" | "sourceCycled") => {
            value_kind(&event["object"]) == Some("self")
                && event.get("nontoken").is_none_or(Value::is_boolean)
                && event.get("fromZone").is_none_or(|zone| {
                    matches!(
                        zone.as_str(),
                        Some("graveyard" | "hand" | "exile" | "library" | "commandZone")
                    )
                })
        }
        Some(
            "permanentTapped"
            | "manaAbilityActivated"
            | "attachedPermanentManaAbilityActivated"
            | "doorUnlocked",
        ) => matches!(value_kind(&event["object"]), Some("self" | "abilitySource")),
        Some("abilityPerformed") => {
            player_action_events::event_player_reference_supported(&event["player"])
                && event["abilityId"]
                    .as_str()
                    .is_some_and(|ability_id| !ability_id.trim().is_empty())
        }
        Some("attachedPermanentTapped") => {
            value_kind(&event["attachment"]) == Some("self")
                && event.get("where").is_none_or(card_filter_supported)
        }
        Some("becameTarget") => {
            targeting_triggers::became_target_event_supported(event).unwrap_or(false)
        }
        Some("cardDrawn" | "controlledCreaturesAttacked") => {
            (event["anyPlayer"].as_bool() == Some(true)
                || player_reference_supported(&event["player"])
                || event["opponentOfSourceController"].as_bool() == Some(true))
                && event.get("anyPlayer").is_none_or(Value::is_boolean)
                && event
                    .get("duringOpponentTurn")
                    .is_none_or(Value::is_boolean)
                && event.get("sourceMustAttack").is_none_or(Value::is_boolean)
                && event_batch::attacker_ownership_supported(event)
                && (event.get("ownership").is_none()
                    || value_kind(event) == Some("controlledCreaturesAttacked"))
                // `SOURCE and/or ATTACKERS`: the source counts whatever the
                // attacker filter says.
                && event.get("includesSource").is_none_or(|includes| {
                    includes.is_boolean()
                        && value_kind(event) == Some("controlledCreaturesAttacked")
                        && event.get("excludeSource").is_none()
                })
                // `other` attackers exclude the observing source; it never
                // combines with the source's own attack.
                && event.get("excludeSource").is_none_or(|exclude| {
                    exclude.is_boolean() && event["sourceMustAttack"].as_bool() != Some(true)
                })
                && event
                    .get("totalPowerAtLeast")
                    .is_none_or(|value| integer_value(value).is_some_and(|value| value > 0))
                && event.get("where").is_none_or(card_filter_supported)
                // CR 702.149a: the source's companions, counted apart from
                // it; a source operand is a well-formed integer once bound.
                && event.get("companions").is_none_or(|companions| {
                    event["sourceMustAttack"].as_bool() == Some(true)
                        && integer_value(&companions["minimum"])
                            .is_some_and(|minimum| minimum >= 1)
                        && (companions["where"].is_null()
                            || card_filter_supported(
                                &source_bound_operands::with_placeholder_bindings(
                                    &json!({ "where": companions["where"].clone() }),
                                )["where"],
                            ))
                })
                && event
                    .get("drawOrdinal")
                    .is_none_or(|ordinal| integer_value(ordinal).is_some_and(|ordinal| ordinal > 0))
                && event
                    .get("exceptFirstInDrawStep")
                    .is_none_or(Value::is_boolean)
        }
        Some("combatDamageReceived") => {
            player_reference_supported(&event["player"])
                && event.get("where").is_none_or(card_filter_supported)
        }
        Some("controlledEffectCausedExactLifeLossToController") => {
            player_reference_supported(&event["player"])
                && event["amount"].as_i64().is_some_and(|amount| amount > 0)
        }
        Some("controlledPermanentManaAbilityActivated") => {
            (event["anyPlayer"].as_bool() == Some(true)
                || player_reference_supported(&event["player"]))
                && (card_filter_supported(&event["where"])
                    || static_related_selector::related_source_filter_supported(&event["where"]))
        }
        Some("controlledPermanentsTapped") => {
            value_kind(&event["player"]) == Some("controllerOf")
                && value_kind(&event["player"]["object"]) == Some("self")
                && card_filter_supported(&event["where"])
        }
        Some("counterRemoved") => suspend_keyword::counter_removed_event_supported(event),
        Some("dilemmaFaced") => player_reference_supported(&event["player"]),
        Some("nonManaAbilityActivatedWithX") => player_reference_supported(&event["player"]),
        Some("objectBecameTargetOfControlledAbility") => {
            player_reference_supported(&event["player"])
        }
        Some("opponentLibraryCardsExiledByControlledEffect") => {
            player_reference_supported(&event["player"])
        }
        Some("randomChoicePerformed") => player_reference_supported(&event["player"]),
        Some("stepBegan") => {
            player_reference_supported(&event["player"])
                && matches!(
                    event["step"].as_str(),
                    Some(
                        "upkeep"
                            | "draw"
                            | "precombatMain"
                            | "postcombatMain"
                            | "endStep"
                            | "beginCombat"
                            | "endOfCombat"
                    )
                )
                && event.get("firstOnly").is_none_or(Value::is_boolean)
                && event.get("mainPhaseOrdinal").is_none_or(|ordinal| {
                    event["step"].as_str().and_then(main_phase_ordinal_of_step) == ordinal.as_u64()
                })
        }
        Some(
            "nonManaAbilityActivated"
            | "abilityActivated"
            | "cardConjured"
            | "scried"
            | "surveilled"
            | "tokenCreated",
        ) => {
            (player_reference_supported(&event["player"])
                || event["opponentOfSourceController"].as_bool() == Some(true))
                && event.get("where").is_none_or(card_filter_supported)
                && event.get("loyaltyOnly").is_none_or(Value::is_boolean)
                && event.get("abilityClass").is_none_or(Value::is_string)
                // `an ability of a creature on the battlefield` (CR 602.2).
                && event
                    .get("sourceZone")
                    .is_none_or(|zone| zone.as_str() == Some("battlefield"))
                && event
                    .get("minimumLoyaltyRemoved")
                    .is_none_or(|value| integer_value(value).is_some_and(|value| value > 0))
        }
        Some("lifeGained" | "lifeLost" | "ringTempted") => {
            player_reference_supported(&event["player"])
                // `whenever you pay life` (CR 119.4): one loss per payment,
                // never the total of a simultaneous loss.
                && event.get("paidOnly").is_none_or(|paid| {
                    value_kind(event) == Some("lifeLost")
                        && paid.is_boolean()
                        && event.get("aggregation").is_none()
                })
        }
        Some("spellCastTargetingControlledCreature" | "spellCastTargetingOpponentOrCreature") => {
            player_reference_supported(&event["player"])
        }
        Some("spellCast") if !cast_events::spell_cast_modifiers_supported(event) => false,
        // `their first spell of the game`: the cast matcher counts the
        // game's cast records; a period other than `game` (the turn is the
        // default) or a period without an ordinal is refused.
        Some("spellCast")
            if event.get("spellCastOrdinalPeriod").is_some_and(|period| {
                period.as_str() != Some("game") || event.get("spellCastOrdinal").is_none()
            }) =>
        {
            false
        }
        Some("cardsEnteredGraveyard" | "dungeonCompleted") => {
            player_reference_supported(&event["player"])
                && event.get("where").is_none_or(card_filter_supported)
        }
        Some("cardsLeftGraveyard") => {
            player_reference_supported(
                event
                    .get("player")
                    .or_else(|| event.get("sourceController"))
                    .unwrap_or(&Value::Null),
            ) && event.get("where").is_none_or(card_filter_supported)
                && event.get("aggregation").is_none_or(|aggregation| {
                    matches!(aggregation.as_str(), Some("perCard" | "oneOrMore"))
                })
                && event
                    .get("greatestPowerAmongControllerCreatures")
                    .is_none_or(Value::is_boolean)
        }
        Some("classLeveled") => {
            value_kind(&event["object"]) == Some("self")
                && integer_value(&event["level"]).is_some_and(|level| level >= 2)
        }
        Some("controlledObjectBecameTarget") => player_reference_supported(&event["player"]),
        Some("countersPlaced") => {
            player_reference_supported(&event["player"])
                && event.get("counter").is_none_or(Value::is_string)
                // The source itself needs no recipient filter.
                && (value_kind(&event["object"]) == Some("self")
                    && event.get("where").is_none()
                    || card_filter_supported(&event["where"]))
                && event.get("anyController").is_none_or(Value::is_boolean)
                && event.get("placedBy").is_none_or(player_reference_supported)
                && event.get("excludeSource").is_none_or(Value::is_boolean)
                && event
                    .get("object")
                    .is_none_or(|object| value_kind(object) == Some("self"))
                && event
                    .get("resultingCount")
                    .is_none_or(|count| integer_value(count).is_some_and(|count| count > 0))
                && counter_placement::counter_occurrence_supported(event)
        }
        Some("librarySearched") => event["anyPlayer"].as_bool() == Some(true),
        Some("opponentCardEnteredGraveyard") => {
            player_reference_supported(&event["player"])
                && event.get("where").is_none_or(card_filter_supported)
                && event.get("preparedOnly").is_none_or(Value::is_boolean)
        }
        Some("opponentDestroyedControlledPermanent") => {
            player_reference_supported(&event["player"]) && card_filter_supported(&event["where"])
        }
        Some("spellCast") => {
            event["anyPlayer"].as_bool() == Some(true)
                || (event["opponentOfSourceController"].as_bool() == Some(true)
                    && cast_events::cast_spell_filter_supported(&event["where"])
                    && event.get("spellCastOrdinal").is_none_or(|ordinal| {
                        integer_value(ordinal).is_some_and(|value| value > 0)
                    })
                    && event
                        .get("manaValueParityDecisionId")
                        .is_none_or(Value::is_string))
                || (player_reference_supported(&event["player"])
                    && cast_events::cast_spell_filter_supported(&event["where"])
                    && event.get("fromZone").is_none_or(Value::is_string)
                    && event.get("fromZoneNot").is_none_or(Value::is_string)
                    && event.get("fromStartingDeck").is_none_or(Value::is_boolean)
                    && event
                        .get("duringOpponentTurn")
                        .is_none_or(Value::is_boolean)
                    && event
                        .get("duringControllerTurn")
                        .is_none_or(Value::is_boolean)
                    && event.get("spellCastOrdinal").is_none_or(|ordinal| {
                        integer_value(ordinal).is_some_and(|value| value > 0)
                    })
                    && event.get("colorDecisionId").is_none_or(Value::is_string))
                    && event
                        .get("creatureTypeDecisionId")
                        .is_none_or(Value::is_string)
                    && event.get("singleTarget").is_none_or(Value::is_boolean)
                    && event.get("sourceIsSelf").is_none_or(Value::is_boolean)
                    && match (
                        event.get("manaSymbol").and_then(Value::as_str),
                        event.get("minimumManaSymbols").and_then(integer_value),
                    ) {
                        (None, None) => true,
                        (Some(symbol), Some(minimum)) => {
                            matches!(symbol, "W" | "U" | "B" | "R" | "G") && minimum > 0
                        }
                        _ => false,
                    }
        }
        Some("spellCopied") => {
            player_reference_supported(&event["player"]) && card_filter_supported(&event["where"])
        }
        Some("stateConditionMet") => condition_supported(&event["condition"]),
        Some(
            "attackDeclaredWithSourceOrCommander"
            | "spellCastOrdinal"
            | "attackingCreatureAbilityTriggered"
            | "tokenCreatedOrSacrificed"
            | "damageDealtToOpponent"
            | "controlledCreaturesCombatDamageToPlayer"
            | "opponentDiscardedCard",
        ) => {
            player_reference_supported(
                event
                    .get("player")
                    .or_else(|| event.get("sourceController"))
                    .unwrap_or(&Value::Null),
            ) && event.get("where").is_none_or(card_filter_supported)
                && event
                    .get("greatestPowerAmongControllerCreatures")
                    .is_none_or(Value::is_boolean)
                && (value_kind(event) != Some("damageDealtToOpponent")
                    || event
                        .get("aggregation")
                        .is_none_or(|v| matches!(v.as_str(), Some("perRecipient" | "oneOrMore"))))
        }
        Some("cardsDiscarded") => player_event_matchers::discard_batch_event_supported(event),
        Some("creatureExploited" | "permanentTransformed") => {
            (event.get("object").is_none() || value_kind(&event["object"]) == Some("self"))
                && event.get("destination").is_none_or(Value::is_string)
                && event.get("player").is_none_or(player_reference_supported)
                && event.get("where").is_none_or(card_filter_supported)
                && event.get("excludeSource").is_none_or(Value::is_boolean)
        }
        Some("opponentDealtDamage") => {
            player_reference_supported(&event["player"])
                && event.get("noncombatOnly").is_none_or(Value::is_boolean)
                && event.get("combatOnly").is_none_or(Value::is_boolean)
                && event
                    .get("aggregation")
                    .is_none_or(|v| matches!(v.as_str(), Some("perRecipient" | "oneOrMore")))
        }
        Some("opponentSmallCreatureBlocks") => player_reference_supported(&event["player"]),
        Some("playerDealtDamage") => player_event_matchers::received_damage_event_supported(event),
        Some("playerDiscardedCard" | "cardCycled") => {
            player_action_events::player_card_action_event_supported(event)
        }
        Some("spellCounteredBy") => player_event_matchers::spell_countered_event_supported(event),
        _ => false,
    }
}

pub(in crate::engine) fn triggered_event_variants(event: &Value) -> Vec<&Value> {
    if value_kind(event) == Some("oneOf") {
        return event["events"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(triggered_event_variants)
            .collect();
    }
    vec![event]
}

pub(in crate::engine) fn triggered_rule_supported(rule: &Value) -> bool {
    if !entry_observation::reference_scope_supported(rule) {
        return false;
    }
    let event_supported = triggered_event_supported(&rule["event"]);
    value_kind(rule) == Some("triggeredAbility")
        && event_supported
        && rule.get("condition").is_none_or(condition_supported)
        && rule.get("eventCondition").is_none_or(condition_supported)
        && rule.get("triggerZone").is_none_or(|zone| {
            matches!(
                zone.as_str(),
                Some(
                    "battlefield"
                        | "graveyard"
                        | "hand"
                        | "exile"
                        | "command"
                        | "commandZoneOrBattlefield"
                        | "graveyardOrBattlefield"
                )
            )
        })
        && zone_of_function::trigger_zone_observed(rule)
        && rule
            .get("minimumClassLevel")
            .is_none_or(|level| integer_value(level).is_some_and(|level| (2..=3).contains(&level)))
        && rule.get("triggerLimit").is_none_or(|limit| {
            (match value_kind(limit) {
                Some("onceEachTurn" | "oncePerGameObject") => true,
                Some("timesEachTurn") => limit["count"].as_u64().is_some_and(|count| count > 0),
                _ => false,
            }) && limit["id"].is_string()
        })
        && rule["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}
