use super::super::*;

pub(in crate::engine) fn static_card_filter_supported(value: &Value) -> bool {
    match value_kind(value) {
        Some("nameEquals") if value_kind(&value["value"]) == Some("storedDecision") => {
            stored_decision_reference_supported(&value["value"])
        }
        Some("and" | "or") => value["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(static_card_filter_supported)
        }),
        Some("not") => static_card_filter_supported(&value["operand"]),
        _ => card_filter_supported(value),
    }
}

/// Whether a filter reads this-turn object history from the event log.
pub(in crate::engine) fn filter_reads_object_history(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(
            "attackedThisTurn"
            | "blockedThisTurn"
            | "wasBlockedThisTurn"
            | "dealtDamageThisTurn"
            | "wasDealtDamageThisTurn"
            | "dealtDamageToControllerThisTurn"
            | "dealtDamageToPlayerThisTurn"
            | "isBlocked",
        ) => true,
        Some(kind) if combat_history::is_combat_history_kind(kind) => true,
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().any(filter_reads_object_history)),
        Some("not") => filter_reads_object_history(&filter["operand"]),
        _ => false,
    }
}

pub(in crate::engine) fn static_object_selector_supported(objects: &Value) -> bool {
    match value_kind(objects) {
        Some("attachedPermanent") => value_kind(&objects["attachment"]) == Some("self"),
        Some("permanents") => {
            permanent_filter_supported(&objects["where"])
                // A static selector is matched without the event log, so it
                // cannot read this-turn object history.
                && !filter_reads_object_history(&objects["where"])
                && objects.get("excludeSource").is_none_or(Value::is_boolean)
                && objects
                    .get("ownership")
                    .is_none_or(|value| matches!(value.as_str(), Some("owned" | "notOwned")))
                && objects.get("controller").is_none_or(|controller| {
                    player_reference_supported(controller)
                        || player_complement_reference_supported(controller)
                        || (value_kind(controller) == Some("opponentsOf")
                            && player_reference_supported(&controller["player"]))
                })
        }
        Some("self") => true,
        // One permanent a granted rule fixed when it was granted (the
        // granting source, CR 611.2c).
        Some("permanentInstance") => objects["instanceId"].is_string(),
        // CR 604.1: the union of coordinated object subjects. Its members are
        // battlefield selectors; a member is never itself a union.
        Some("union") => objects["selectors"].as_array().is_some_and(|members| {
            members.len() >= 2
                && members.iter().all(|member| {
                    matches!(
                        value_kind(member),
                        Some("self" | "attachedPermanent" | "permanents")
                    ) && static_object_selector_supported(member)
                })
        }),
        Some("spells") => {
            card_filter_supported(&objects["where"])
                && objects
                    .get("controller")
                    .is_none_or(player_reference_supported)
        }
        _ => false,
    }
}

pub(in crate::engine) fn static_keyword_selector_supported(objects: &Value) -> bool {
    static_object_selector_supported(objects)
        && objects.get("history").is_none_or(|history| {
            value_kind(history) == Some("receivedCountersPlacedBy")
                && value_kind(&history["player"]) == Some("controllerOf")
                && value_kind(&history["player"]["object"]) == Some("self")
                && history["counter"].is_string()
                && integer_value(&history["minimum"]).is_some_and(|minimum| minimum > 0)
                && history["turn"].as_str() == Some("current")
        })
}

/// The modifier kinds whose runtime readers match their objects through the
/// shared static selector matchers (`static_selector_matches`,
/// `static_keyword_selector_matches`), which evaluate a union selector. A
/// reader that inspects the selector's own fields cannot read a union.
const UNION_SELECTOR_MODIFIERS: &[&str] = &[
    "grantActivatedAbility",
    "grantKeyword",
    "grantKeywordAbility",
    "grantProtection",
    "grantStaticAbility",
    "grantTriggeredAbility",
    "grantWard",
    "loseAllAbilities",
    "modifyPowerToughness",
    "setBasePowerToughness",
];

/// A static modifier on a union of object subjects is executable only when
/// its reader evaluates the union (`UNION_SELECTOR_MODIFIERS`).
fn union_selector_reader_supported(modifier: &Value) -> bool {
    value_kind(&modifier["objects"]) != Some("union")
        || value_kind(modifier).is_some_and(|kind| UNION_SELECTOR_MODIFIERS.contains(&kind))
}

pub(in crate::engine) fn battlefield_static_modifier_supported(modifier: &Value) -> bool {
    if !union_selector_reader_supported(modifier) {
        return false;
    }
    // Only the P/T bonus and the base P/T evaluate an amount for each
    // affected object.
    if !matches!(
        value_kind(modifier),
        Some("modifyPowerToughness" | "setBasePowerToughness")
    ) && static_affected_object::reads_affected_object(modifier)
    {
        return false;
    }
    if let Some(supported) = quantity_replacement::quantity_modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) = draw_replacement::draw_replacement_modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) =
        player_event_replacement::player_event_replacement_modifier_supported(modifier)
    {
        return supported;
    }
    if let Some(supported) = player_static_modifiers::modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) = static_damage_prevention::modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) = creature_tap_cost::keyword_action_contribution_supported(modifier) {
        return supported;
    }
    if let Some(supported) = land_mana_replacement::modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) = evasion_exception::modifier_supported(modifier) {
        return supported;
    }
    if let Some(supported) = GameEngine::static_keyword_loss_supported(modifier) {
        return supported;
    }
    if value_kind(modifier) == Some("replaceDamage") {
        return damage_replacement::damage_replacement_modifier_supported(modifier);
    }
    if value_kind(modifier) == Some("replaceLifeGain") {
        return life_gain_replacement::life_gain_replacement_modifier_supported(modifier);
    }
    match value_kind(modifier) {
        Some("attackEachCombatIfAble" | "cantAttackOwner") => {
            value_kind(&modifier["object"]) == Some("self")
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("attackTax") => {
            attack_tax::protected_player_reference_supported(&modifier["protectedPlayer"])
                && numeric_expression_supported(&modifier["amount"])
                && modifier
                    .get("protectPlaneswalkers")
                    .is_none_or(Value::is_boolean)
                && modifier.get("condition").is_none_or(condition_supported)
                && modifier
                    .get("attackers")
                    .is_none_or(permanent_filter_supported)
        }
        Some("cantAttackSourceController") => {
            static_object_selector_supported(&modifier["objects"])
                && matches!(
                    modifier["defenders"].as_str(),
                    Some("player" | "playerAndPlaneswalkers")
                )
        }
        Some("cantBeBlockedByMonocolored") => {
            player_reference_supported(&modifier["player"])
                && card_filter_supported(&modifier["where"])
        }

        Some("cantBeSacrificed") => {
            value_kind(&modifier["object"]) == Some("self")
                || static_object_selector_supported(&modifier["objects"])
        }
        Some("cantLoseGame") => player_reference_supported(&modifier["player"]),
        Some("commanderEligible") => true,
        Some("controlledPermanentsEnterUntapped") => {
            player_reference_supported(&modifier["player"])
                && card_filter_supported(&modifier["where"])
        }
        Some("convertUnspentMana") => {
            player_reference_supported(&modifier["player"])
                && modifier["to"]
                    .as_str()
                    .is_some_and(|symbol| matches!(symbol, "W" | "U" | "B" | "R" | "G" | "C"))
        }
        Some("defendingPlayerCombatRestriction") => {
            defending_player_restriction::modifier_supported(modifier)
        }
        Some("doubleDamageFromChosenType") => {
            player_reference_supported(&modifier["player"]) && modifier["decisionId"].is_string()
        }
        Some("grantCascadeToSpells") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["minimumManaValue"]).is_some_and(|minimum| minimum >= 0)
                && stack_filter_supported(&modifier["where"])
                && spell_grant_origin_supported(modifier)
        }
        Some("grantProtectionChosenCardType") => {
            static_object_selector_supported(&modifier["objects"])
                && player_reference_supported(&modifier["player"])
                && modifier["decisionId"].is_string()
        }
        Some("increaseControlledNoncombatDamage" | "ignoreZeroLoyaltyStateAction") => {
            player_reference_supported(&modifier["player"])
                && (value_kind(modifier) == Some("ignoreZeroLoyaltyStateAction")
                    || integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0))
        }
        Some("increaseDamageBySourceCounter") => {
            player_reference_supported(&modifier["player"])
                && value_kind(&modifier["counterSource"]) == Some("self")
                && modifier["counter"].is_string()
        }
        Some("maximumHandSize") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount >= 0)
        }
        Some("multiplyAttachedPlayerLifeLoss") => {
            integer_value(&modifier["factor"]).is_some_and(|factor| factor > 1)
        }
        Some("multiplyLifeGain") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["factor"]).is_some_and(|factor| factor > 1)
        }
        Some("multiplyUnownedControlledTriggeredAbility") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["additionalTriggers"]).is_some_and(|count| count > 0)
        }
        Some("noMaximumHandSize") => player_reference_supported(&modifier["player"]),
        Some("playCardsFromTopLibrary") => {
            player_reference_supported(&modifier["player"])
                && card_filter_supported(&modifier["where"])
                && modifier.get("asThoughFlash").is_none_or(Value::is_boolean)
                && modifier
                    .get("additionalCost")
                    .is_none_or(casting_permission_modes::permission_additional_cost_supported)
        }
        Some("preventCreatureDamageToSelf") => value_kind(&modifier["object"]) == Some("self"),
        Some("preventMinusOneCounters") => {
            player_reference_supported(&modifier["player"])
                && card_filter_supported(&modifier["where"])
        }
        Some("preventPlayersDrawCards") => true,
        Some("prohibitPlayerAction") => {
            life::prohibited_player_set_supported(&modifier["players"])
                && life::prohibited_player_action_supported(&modifier["action"])
                && modifier
                    .get("sourceZones")
                    .is_none_or(|zones| life::prohibited_land_play_zones_supported(modifier, zones))
                && life::prohibited_life_payment_uses_supported(modifier)
        }
        // CR 101.2: what the players' spells and abilities can't make their
        // own controller do (`search_prohibition.rs`).
        Some("prohibitCausedAction") => {
            life::prohibited_player_set_supported(&modifier["controllers"])
                && modifier["action"].as_str() == Some("searchOwnLibrary")
        }
        // CR 724.2, 701.23: Opposition Agent (`player_control.rs`).
        Some("controlSearchingPlayers") => {
            life::prohibited_player_set_supported(&modifier["players"])
        }
        Some("exileCardsFoundInLibrary") => player_control::exile_found_cards_supported(modifier),
        Some("removeLegendaryFromTokenCopy") => true,
        Some("retainChosenBasicLandType") => modifier["decisionId"].is_string(),
        Some("retainUnspentMana") => {
            player_reference_supported(&modifier["player"])
                && modifier["symbols"].as_array().is_some_and(|symbols| {
                    !symbols.is_empty()
                        && symbols.iter().all(|symbol| {
                            symbol.as_str().is_some_and(|symbol| {
                                matches!(symbol, "W" | "U" | "B" | "R" | "G" | "C")
                            })
                        })
                })
        }
        Some("revealHands") => player_reference_supported(&modifier["players"]),
        Some("suppressTriggerCreation") => {
            value_kind(&modifier["causedBy"]) == Some("enterBattlefield")
                && value_kind(&modifier["causedBy"]["object"]) == Some("eventObject")
                && card_filter_supported(&modifier["causedBy"]["object"]["where"])
        }
        Some(
            "skipDrawStep"
            | "playerHexproof"
            | "playerShroud"
            | "preventPlayerDamage"
            | "redirectPlayerDamageToAttachedPermanent",
        ) => {
            player_reference_supported(&modifier["player"])
                && (value_kind(modifier) != Some("redirectPlayerDamageToAttachedPermanent")
                    || value_kind(&modifier["attachment"]) == Some("self"))
        }
        Some("attackAlone") => static_object_selector_supported(&modifier["object"]),
        Some("controlAttachedPermanent") => value_kind(&modifier["attachment"]) == Some("self"),
        Some("copyAttachedFromStoredCreature") => {
            value_kind(&modifier["attachment"]) == Some("self")
                && modifier["decisionId"].is_string()
        }
        Some("dungeonEntryRestriction") => modifier["procedure"].is_string(),
        Some("exileOpponentCreatureInsteadOfDying") => {
            player_reference_supported(&modifier["player"])
                && modifier.get("where").is_none_or(card_filter_supported)
                && modifier
                    .get("onReplaced")
                    .is_none_or(triggered_rule_supported)
        }
        Some("gemstoneCavernsOpeningHand" | "lookAtTopLibrary" | "castChosenCreatureFromTop") => {
            player_reference_supported(&modifier["player"])
        }
        Some("goadAttachedPermanent") => value_kind(&modifier["attachment"]) == Some("self"),
        Some("goadedOpponentsCantBlock") => player_reference_supported(&modifier["player"]),
        Some("grantFirstTapCounterTrigger") => player_reference_supported(&modifier["player"]),

        Some("grantWardToCounteredPermanents") => {
            player_reference_supported(&modifier["player"])
                && value_kind(&modifier["cost"]) == Some("payMana")
                && modifier["cost"]["manaCost"]
                    .as_str()
                    .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        }
        Some("ignoreLegendRuleForSubtype") => {
            player_reference_supported(&modifier["player"]) && modifier["subtype"].is_string()
        }
        Some("increaseOpponentPlaneswalkerLoyaltyActivationCost") => {
            integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
        }
        Some("limitAttackersAtControlledPlaneswalkers") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["maximum"]).is_some_and(|maximum| maximum > 0)
        }
        Some("minimumBlockers") => {
            static_object_selector_supported(&modifier["objects"])
                && integer_value(&modifier["count"]).is_some_and(|count| count > 1)
        }
        Some("preventOpponentDamageAmount") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
        }
        Some("preventOpponentForcedSacrifice") => player_reference_supported(&modifier["player"]),

        Some("reduceAuraTargetingCasting") => {
            static_object_selector_supported(&modifier["object"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
        }
        Some("reduceEquipmentTargetingActivation") => {
            static_object_selector_supported(&modifier["object"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
                && modifier
                    .get("abilityKind")
                    .is_none_or(|kind| kind.as_str() == Some("equip"))
        }
        Some(
            "doesNotUntap"
            | "loseAllAbilities"
            | "cantBeBeamedUp"
            | "preventCounters"
            | "hexproofFromOwnColors",
        ) => {
            static_object_selector_supported(&modifier["objects"])
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("addAllBasicLandTypes") => static_object_selector_supported(&modifier["objects"]),
        // CR 105.2c: colours of cards outside the battlefield and spells.
        Some("addCardColors") => card_color_effects::card_color_effect_supported(modifier),
        Some("addCardType") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["cardType"].is_string()
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("addChosenSubtype") => {
            value_kind(&modifier["object"]) == Some("self")
                && value_kind(&modifier["choice"]) == Some("chosenCreatureType")
                && modifier["choice"]["decisionId"].is_string()
        }
        Some("addColor") => {
            static_object_selector_supported(&modifier["objects"])
                && card_color_effects::static_colors_supported(&modifier["colors"])
        }
        Some("addEnteringCounters") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["counter"].is_string()
                && numeric_expression_supported(&modifier["count"])
        }
        Some("addSubtype") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["subtype"].is_string()
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("addSupertype") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["supertype"].is_string()
        }
        Some("additionalActivation" | "reduceActivationCost") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["abilityClass"].is_string()
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
        }
        Some("additionalActivationCost") => {
            player_reference_supported(&modifier["players"])
                && value_kind(&modifier["abilities"]) == Some("activatedAbilities")
                && static_card_filter_supported(&modifier["abilities"]["sourceWhere"])
                && value_kind(&modifier["abilities"]["where"]) == Some("not")
                && value_kind(&modifier["abilities"]["where"]["operand"]) == Some("isManaAbility")
                && cost_supported(&modifier["cost"])
        }
        Some("additionalCastingCost") => {
            casting_cost::spell_target_modifier_supported(modifier)
                && player_reference_supported(&modifier["players"])
                && static_card_filter_supported(&modifier["where"])
                && cost_supported(&modifier["cost"])
                && modifier.get("condition").is_none_or(condition_supported)
                && modifier
                    .get("duringCasterTurn")
                    .is_none_or(Value::is_boolean)
                // `for each other spell that player has cast this turn` (CR
                // 601.2f): the increase is paid once per recorded event.
                && modifier.get("perEvent").is_none_or(|per_event| {
                    modifier.get("spellTarget").is_none()
                        && event_history::casting_event_history_supported(per_event)
                })
        }
        Some("additionalLandPlay") => {
            player_static_modifiers::static_player_population_supported(&modifier["player"])
                && integer_value(&modifier["count"]).is_some_and(|count| count > 0)
        }
        Some("allStackObjectsCantBeCountered") => true,
        Some("allowAttackWithDefender") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("assignCombatDamageUsingAbsolutePower") => {
            static_object_selector_supported(&modifier["objects"])
        }
        Some("assignCombatDamageUsingToughness") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["onlyIfToughnessGreater"].is_boolean()
        }
        Some("attachedCombatDamageExileDamagedCreature") => {
            value_kind(&modifier["attachment"]) == Some("self")
        }
        Some("attachedDamageDraw") => value_kind(&modifier["attachment"]) == Some("self"),
        Some("blockCapacity") => combat_requirements::block_capacity_modifier_supported(modifier),
        Some("blockRestriction") => {
            static_object_selector_supported(&source_bound_operands::with_placeholder_bindings(
                &modifier["attackers"],
            )) && static_object_selector_supported(
                &source_bound_operands::with_placeholder_bindings(&modifier["blockers"]),
            )
        }
        Some("cantBeBlocked") => {
            value_kind(&modifier["object"]) == Some("self")
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("cantBeCountered") => match value_kind(&modifier["objects"]) {
            Some("spells") => {
                player_reference_supported(&modifier["objects"]["controller"])
                    && modifier["objects"]
                        .get("where")
                        .is_none_or(card_filter_supported)
            }
            Some("stackAbilities") => {
                player_reference_supported(&modifier["objects"]["controller"])
                    && modifier["objects"].get("where").is_none()
            }
            _ => false,
        },
        Some("cantBeTargeted" | "cantBecomeUntapped") => {
            static_object_prohibitions::static_object_prohibition_supported(modifier)
                .unwrap_or(false)
        }
        Some("castLimitPerTurn") => {
            player_static_modifiers::static_player_population_supported(&modifier["players"])
                && card_filter_supported(&modifier["where"])
                && integer_value(&modifier["maximum"]).is_some_and(|maximum| maximum > 0)
        }
        Some("castOnlyDuringOwnTurn") => value_kind(&modifier["players"]) == Some("eachPlayer"),
        Some("castingPermission") => {
            player_reference_supported(&modifier["players"])
                && matches!(
                    modifier["sourceZone"].as_str(),
                    Some("hand" | "graveyard" | "exile")
                )
                && static_card_filter_supported(&modifier["where"])
                && modifier["withoutPayingManaCost"].is_boolean()
                && modifier["asThoughFlash"].is_boolean()
                && modifier
                    .get("duringControllerTurnOnly")
                    .is_none_or(Value::is_boolean)
                && modifier.get("linkedToSource").is_none_or(Value::is_boolean)
                // `cards exiled with this creature` (CR 607.2a).
                && modifier.get("cards").is_none_or(|cards| {
                    value_kind(cards) == Some("cardsExiledWithSource")
                        && linked_exile_owner_supported(cards)
                        && modifier["sourceZone"].as_str() == Some("exile")
                })
                && modifier
                    .get("action")
                    .is_none_or(|action| action.as_str() == Some("playLand"))
                && modifier
                    .get("spendManaAsThough")
                    .is_none_or(mana_spending_policy::spend_as_though_supported)
                && modifier.get("onceEachTurn").is_none_or(Value::is_boolean)
                // `using its bestow ability`: only the keyword's casts.
                && modifier
                    .get("usingKeyword")
                    .is_none_or(|keyword| keyword.as_str() == Some("bestow"))
                && modifier.get("additionalCost").is_none_or(|cost| {
                    resolution_optional_card_cost_supported(cost)
                        || (modifier["sourceZone"].as_str() != Some("hand")
                            && casting_permission_modes::permission_additional_cost_supported(cost))
                })
        }

        Some("alternativeCastingCost") => casting_cost::static_alternative_cost_supported(modifier),
        Some("combatNonmanaActionsProhibited") => true,
        Some("grantAbility") => {
            value_kind(&modifier["objects"]) == Some("permanents")
                && value_kind(&modifier["objects"]["where"]) == Some("and")
                && modifier["objects"]["where"]["operands"]
                    .as_array()
                    .is_some_and(|operands| {
                        operands.len() == 2
                            && value_kind(&operands[0]) == Some("cardTypeContains")
                            && operands[0]["value"].as_str() == Some("Land")
                            && value_kind(&operands[1]) == Some("nameEquals")
                            && stored_decision_reference_supported(&operands[1]["value"])
                    })
                && mana_rule_supported(&modifier["ability"])
        }
        Some("grantActivatedAbilitiesFromLinkedExile") => {
            static_object_selector_supported(&modifier["objects"])
                && value_kind(&modifier["cards"]) == Some("cards")
                && value_kind(&modifier["cards"]["zone"]) == Some("exile")
                && card_filter_supported(&modifier["cards"]["where"])
                && value_kind(&modifier["cards"]["linkedSource"]) == Some("self")
        }
        Some("grantActivatedAbilitiesFromZone") => {
            static_object_selector_supported(&modifier["objects"])
                && value_kind(&modifier["cards"]) == Some("cards")
                && matches!(
                    value_kind(&modifier["cards"]["zone"]),
                    Some("graveyard" | "exile")
                )
                && player_reference_supported(&modifier["cards"]["zone"]["player"])
                && card_filter_supported(&modifier["cards"]["where"])
        }
        Some("grantActivatedAbility") => {
            static_object_selector_supported(&modifier["objects"])
                && (activated_rule_supported(&modifier["ability"])
                    || mana_rule_supported(&modifier["ability"]))
        }
        Some("grantConspire") => {
            value_kind(&modifier["spells"]) == Some("spells")
                && player_reference_supported(&modifier["spells"]["controller"])
                && stack_filter_supported(&modifier["spells"]["where"])
                && spell_grant_origin_supported(modifier)
        }
        Some("grantConvoke" | "grantImprovise") => {
            value_kind(&modifier["spells"]) == Some("spells")
                && player_reference_supported(&modifier["spells"]["controller"])
                && stack_filter_supported(&modifier["spells"]["where"])
                && spell_grant_origin_supported(modifier)
        }
        Some("grantFlashCasting") => {
            player_reference_supported(&modifier["player"])
                // The grantees relative to the source's controller.
                && modifier.get("players").is_none_or(|players| {
                    value_kind(players) == Some("eachPlayer")
                        || (value_kind(players) == Some("opponentsOf")
                            && value_kind(&players["player"]) == Some("controllerOf"))
                })
                && card_filter_supported(&modifier["where"])
                && modifier["firstEachTurn"].is_boolean()
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("grantFlashbackInGraveyard") => {
            player_reference_supported(&modifier["player"])
                && card_filter_supported(&modifier["where"])
                && (value_kind(&modifier["cost"]) == Some("manaCostOfCard")
                    || cost_supported(&modifier["cost"]))
                && modifier
                    .get("duringControllerTurnOnly")
                    .is_none_or(Value::is_boolean)
        }
        Some("grantKeyword") => {
            (static_keyword_selector_supported(&modifier["objects"])
                || (static_related_selector::related_static_selector_supported(
                    &modifier["objects"],
                ) && modifier["keyword"].as_str().is_some_and(|keyword| {
                    // Riot and the combat markers read their selector
                    // through their own matchers, which see no relation.
                    keyword != "riot"
                        && !attack_defender_restriction::is_combat_restriction_marker(keyword)
                })))
                && (keyword_kind_supported(&json!({ "kind": modifier["keyword"] }))
                    || modifier["keyword"].as_str() == Some("myriad"))
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some(
            "grantKeywordAbility" | "grantStaticAbility" | "grantCardRule" | "cardsCantBeTargeted",
        ) => effective_rules::granted_rule_modifier_supported(modifier).unwrap_or(false),
        Some("grantKeywordToSpells") => {
            player_reference_supported(&modifier["player"])
                && static_card_filter_supported(&modifier["where"])
                && modifier["keyword"]
                    .as_str()
                    .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
        }
        Some("grantManaAbility") => {
            static_object_selector_supported(&modifier["objects"])
                && mana_value_supported(&modifier["mana"])
                && modifier.get("spendRestriction").is_none_or(|restriction| {
                    value_kind(restriction) == Some("castSpell")
                        && card_filter_supported(&restriction["where"])
                })
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("grantProtection") => {
            static_object_selector_supported(&modifier["objects"])
                && protection_qualities_supported(&modifier["from"])
        }
        Some("grantReplicate") => {
            value_kind(&modifier["spells"]) == Some("spells")
                && player_reference_supported(&modifier["spells"]["controller"])
                && stack_filter_supported(&modifier["spells"]["where"])
                && value_kind(&modifier["cost"]) == Some("payMana")
                && modifier["cost"]["manaCost"]
                    .as_str()
                    .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        }
        Some("grantRiot") => static_object_selector_supported(&modifier["objects"]),
        Some("grantTriggeredAbility") => {
            static_object_selector_supported(&modifier["objects"])
                && triggered_rule_supported(&modifier["ability"])
        }
        Some("grantWard") => {
            static_object_selector_supported(&modifier["objects"])
                && ward_ability_supported(&json!({
                    "kind": "ward",
                    "cost": modifier["cost"].clone(),
                }))
        }
        Some("ignoreHexproof" | "suppressWard") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier.get("anyPlayer").is_none_or(Value::is_boolean)
        }
        Some(face_up_prohibition::PROHIBIT_TURN_FACE_UP) => {
            face_up_prohibition::modifier_supported(modifier)
        }
        Some("increaseDrawReplacementCount") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
        }
        Some("increaseEachDrawCount") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
                && modifier
                    .get("exceptFirstInDrawStep")
                    .is_none_or(Value::is_boolean)
        }
        Some("lookAtFaceDownAnyTime") => {
            hidden_visibility::face_down_look_modifier_supported(modifier)
        }
        Some("minimumCastingMana") => {
            player_reference_supported(&modifier["players"])
                && static_card_filter_supported(&modifier["where"])
                && integer_value(&modifier["amount"]).is_some_and(|amount| amount > 0)
                && modifier["whileSourceUntapped"].is_boolean()
        }
        Some("modifyActivationCost") => casting_cost::modify_activation_cost_supported(modifier),
        Some("modifyPowerToughness") => {
            (static_object_selector_supported(&modifier["objects"])
                || static_related_selector::related_static_selector_supported(&modifier["objects"]))
                && static_affected_object::affected_object_amount_supported(&modifier["power"])
                && static_affected_object::affected_object_amount_supported(&modifier["toughness"])
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("modifyPowerToughnessByCreatureTypeCount") => {
            static_object_selector_supported(&modifier["objects"])
                && integer_value(&modifier["maximum"]).is_some_and(|maximum| maximum > 0)
        }
        Some("multiplyManaProduction") => {
            player_reference_supported(&modifier["player"])
                && integer_value(&modifier["factor"]).is_some_and(|factor| factor > 1)
        }
        Some("multiplyMill") => {
            value_kind(&modifier["players"]) == Some("opponentsOf")
                && player_reference_supported(&modifier["players"]["player"])
                && integer_value(&modifier["factor"]).is_some_and(|factor| factor > 1)
        }
        Some("multiplyTriggeredAbility") => {
            static_object_selector_supported(&modifier["sources"])
                && integer_value(&modifier["additionalTriggers"]).is_some_and(|count| count > 0)
                && modifier.get("eventWhere").is_none_or(|event| {
                    match (value_kind(event), event.get("object")) {
                        (Some("lifeGained"), None) => player_reference_supported(&event["player"]),
                        (Some("permanentEntered"), None) => card_filter_supported(&event["where"]),
                        // A typed causing event and its causing-object query.
                        (Some("permanentEntered" | "declaredAttacker"), Some(object)) => {
                            value_kind(object) == Some("permanents")
                                && static_object_selector_supported(object)
                        }
                        _ => false,
                    }
                })
        }
        Some("nonbasicLandsBecomeMountains") => condition_supported(&modifier["condition"]),
        Some("nonbasicLandsEnterTapped") => true,
        Some("optionalUntap" | "blockByLowerPowerRestriction") => {
            value_kind(&modifier["object"]) == Some("self")
        }
        Some("permanentsEnterTapped") => static_object_selector_supported(&modifier["objects"]),
        // CR 707.9, 616.1c: each entering permanent of the collection enters
        // as a copy of the modifier's source.
        Some("permanentsEnterAsCopy") => {
            value_kind(&modifier["objects"]) == Some("permanents")
                && static_object_selector_supported(&modifier["objects"])
                && modifier["objects"].get("ownership").is_none()
                && value_kind(&modifier["copyOf"]) == Some("self")
        }
        Some("playLandsFromGraveyard") => player_reference_supported(&modifier["player"]),
        Some("preventDamage") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier.get("combatOnly").is_none_or(Value::is_boolean)
        }

        Some("prohibitActivation") => {
            value_kind(&modifier["abilities"]) == Some("activatedAbilities")
                && static_card_filter_supported(&modifier["abilities"]["sourceWhere"])
                && modifier["abilities"]
                    .get("sourceController")
                    .is_none_or(static_controller_relation_supported)
                && (modifier["abilities"]["where"].is_null()
                    || value_kind(&modifier["abilities"]["where"]) == Some("not")
                        && value_kind(&modifier["abilities"]["where"]["operand"])
                            == Some("isManaAbility"))
        }
        Some("prohibitCast") => {
            value_kind(&modifier["players"]) == Some("opponentsOf")
                && player_reference_supported(&modifier["players"]["player"])
                && player_reference_supported(&modifier["duringTurnOf"])
        }
        Some("prohibitCastFromNonHand") => {
            value_kind(&modifier["players"]) == Some("opponentsOf")
                && player_reference_supported(&modifier["players"]["player"])
        }
        Some("prohibitCastFromZones") => {
            player_static_modifiers::static_player_population_supported(&modifier["players"])
                && cast_zone_set_supported(&modifier["zones"])
                && card_filter_supported(&modifier["where"])
        }
        Some("prohibitEnterBattlefieldFromZones") => {
            modifier["zones"].as_array().is_some_and(|zones| {
                !zones.is_empty()
                    && zones.iter().all(|zone| {
                        matches!(
                            zone.as_str(),
                            Some("graveyard" | "library" | "exile" | "hand")
                        )
                    })
            }) && card_filter_supported(&modifier["where"])
        }
        Some("prohibitUncastBattlefieldEntry") => {
            card_filter_supported(&modifier["where"])
                && modifier["destination"].as_str() == Some("exile")
        }
        Some("reduceCastingCost") => {
            player_query::population_supported(&modifier["player"])
                && casting_cost::reduction_spell_filter_supported(modifier)
                && numeric_expression_supported(&modifier["amount"])
                && modifier
                    .get("coloredMana")
                    .is_none_or(casting_cost::colored_reduction_supported)
                && modifier.get("firstEachTurn").is_none_or(Value::is_boolean)
                && modifier
                    .get("castOrdinal")
                    .is_none_or(casting_cost::cast_ordinal_supported)
                && casting_cost::spell_target_modifier_supported(modifier)
                && modifier
                    .get("duringOtherPlayersTurns")
                    .is_none_or(Value::is_boolean)
                && modifier.get("sourceZone").is_none_or(|zone| {
                    matches!(
                        zone.as_str(),
                        Some("hand" | "graveyard" | "exile" | "commandZone")
                    )
                })
                && modifier.get("sourceZoneNot").is_none_or(|zone| {
                    matches!(
                        zone.as_str(),
                        Some("hand" | "graveyard" | "exile" | "commandZone")
                    )
                })
                && modifier.get("excludeSource").is_none_or(Value::is_boolean)
                && modifier.get("spellOwner").is_none_or(|relation| {
                    matches!(
                        relation.as_str(),
                        Some("abilityController" | "notAbilityController")
                    )
                })
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("removeCardTypeWhile") => {
            value_kind(&modifier["object"]) == Some("self")
                && modifier["cardType"].is_string()
                && condition_supported(&modifier["condition"])
        }
        Some("removeSupertype") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["supertype"].as_str() == Some("Legendary")
                && modifier.get("condition").is_none()
        }
        Some("replaceGraveyardDestination") => {
            replacement_pipeline::graveyard_destination_modifier_supported(modifier)
        }
        Some("setAllColors") => static_object_selector_supported(&modifier["objects"]),
        Some("setBasePowerToughness") => {
            static_object_selector_supported(&modifier["objects"])
                && static_affected_object::affected_object_amount_supported(&modifier["power"])
                && static_affected_object::affected_object_amount_supported(&modifier["toughness"])
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("setCardColors") => card_color_effects::card_color_effect_supported(modifier),
        Some("setCardTypes" | "modifySubtypeSet") => {
            GameEngine::static_type_modifier_supported(modifier)
        }
        Some("setColor") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["colors"]
                    .as_array()
                    .is_some_and(|colors| colors.iter().all(Value::is_string))
        }
        Some("setLandSubtype") => {
            static_object_selector_supported(&modifier["objects"])
                && matches!(
                    modifier["subtype"].as_str(),
                    Some("Plains" | "Island" | "Swamp" | "Mountain" | "Forest")
                )
        }
        Some("setName") => {
            static_object_selector_supported(&modifier["objects"]) && modifier["name"].is_string()
        }
        Some("setPower") => {
            static_object_selector_supported(&modifier["objects"])
                && numeric_expression_supported(&modifier["power"])
                && modifier.get("condition").is_none_or(condition_supported)
        }
        Some("setStoredColor") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["decisionId"].is_string()
        }
        Some("setSubtypes") => {
            static_object_selector_supported(&modifier["objects"])
                && modifier["subtypes"]
                    .as_array()
                    .is_some_and(|subtypes| subtypes.iter().all(Value::is_string))
        }
        // Only a characteristic-defining ability sets toughness alone.
        Some("setToughness") => {
            modifier["layer"].as_str() == Some("7a")
                && value_kind(&modifier["objects"]) == Some("self")
                && numeric_expression_supported(&modifier["toughness"])
        }
        Some("spendManaAsAnyColorForActivatedAbilities") => {
            static_object_selector_supported(&modifier["objects"])
        }
        Some("untapDuringOtherPlayersUntap") => value_kind(&modifier["object"]) == Some("self"),
        _ => static_player_permissions::static_player_permission_modifier_supported(modifier),
    }
}

pub(in crate::engine) fn battlefield_static_rule_supported(rule: &Value) -> bool {
    zone_of_function::static_zone_of_function(rule) == Some(ZoneOfFunction::Battlefield)
        && rule.get("condition").is_none_or(condition_supported)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            !modifiers.is_empty() && modifiers.iter().all(battlefield_static_modifier_supported)
        })
}

pub(in crate::engine) fn casting_static_rule_supported(rule: &Value) -> bool {
    zone_of_function::static_zone_of_function(rule) == Some(ZoneOfFunction::StackOrCast)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            !modifiers.is_empty()
                && modifiers.iter().all(|modifier| {
                    casting_cost::own_casting_increase_supported(modifier)
                        || mana_spending_policy::x_mana_restriction_modifier_supported(modifier)
                        || mana_spending_policy::mana_payment_prohibition_supported(modifier)
                        || (value_kind(modifier) == Some("reduceOwnGenericCastingCost")
                            && numeric_expression_supported(&modifier["amount"])
                            && modifier
                                .get("coloredMana")
                                .is_none_or(casting_cost::colored_reduction_supported)
                            && modifier
                                .get("targetWhere")
                                .is_none_or(card_filter_supported)
                            && modifier
                                .get("targetCandidates")
                                .is_none_or(target_candidates_supported)
                            && modifier.get("condition").is_none_or(condition_supported))
                })
        })
}

pub(in crate::engine) fn eminence_static_rule_supported(rule: &Value) -> bool {
    zone_of_function::static_zone_of_function(rule)
        == Some(ZoneOfFunction::CommandZoneOrBattlefield)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            !modifiers.is_empty()
                && modifiers.iter().all(|modifier| {
                    value_kind(modifier) == Some("reduceCastingCost")
                        && battlefield_static_modifier_supported(modifier)
                })
        })
}

/// A controller relation the runtime reads relative to the static's own
/// controller (`GameEngine::controller_relation_matches`): that player, or
/// every other player.
fn static_controller_relation_supported(relation: &Value) -> bool {
    let is_static_controller = |player: &Value| {
        value_kind(player) == Some("controllerOf") && value_kind(&player["object"]) == Some("self")
    };
    match value_kind(relation) {
        Some("controllerOf") => is_static_controller(relation),
        Some("opponentsOf" | "playersExcept") => is_static_controller(&relation["player"]),
        _ => false,
    }
}
