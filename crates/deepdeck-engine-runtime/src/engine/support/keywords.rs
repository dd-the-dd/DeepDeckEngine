use super::super::*;

pub(in crate::engine) fn keyword_kind_supported(value: &Value) -> bool {
    if value_kind(value).is_some_and(landwalk::is_landwalk_keyword)
        || landwalk::qualified_landwalk_supported(value)
    {
        return true;
    }
    matches!(
        value_kind(value),
        Some(
            "assist"
                | "banding"
                | "cipher"
                | "cantBlock"
                | "cantAttack"
                | "cantBeBlocked"
                | "attackEachCombatIfAble"
                | "blockEachCombatIfAble"
                | "changeling"
                | "daybound"
                | "deathtouch"
                | "devoid"
                | "defender"
                | "delve"
                | "doubleStrike"
                | "fear"
                | "flanking"
                | "flash"
                | "flashIfTargetsCommander"
                | "firstStrike"
                | "flying"
                | "sunburst"
                | "haste"
                | "hexproof"
                | "horsemanship"
                | "indestructible"
                | "infect"
                | "intimidate"
                | "lifelink"
                | "menace"
                | "myriad"
                | "nightbound"
                | "mustBeBlockedIfAble"
                | "assignsNoCombatDamage"
                | "assignsCombatDamageAsThoughUnblocked"
                | "assignsCombatDamageUsingToughness"
                | "canAttackAsThoughNoDefender"
                | "cantBeRegenerated"
                | "allMustBlockIfAble"
                | "cantAttackAlone"
                | "cantBlockAlone"
                | "canBlockAdditionalCreature"
                | "canBlockAnyNumber"
                | "maxOneBlocker"
                | "openingHandBattlefield"
                | "prowess"
                | "persist"
                | "protectionFromOpponents"
                | "reach"
                | "readAhead"
                | "riot"
                | "shadow"
                | "splitSecond"
                | "exalted"
                | "shroud"
                | "skulk"
                | "storied"
                | "startYourEngines"
                | "phasing"
                | "compleated"
                | "trample"
                | "umbraArmor"
                | "undying"
                | "vigilance"
                | "wither"
        )
    ) || (value_kind(value) == Some("toxic")
        && integer_value(&value["count"]).is_some_and(|count| count > 0))
        || tribute::tribute_ability_supported(value)
}

/// CR 702.16a: protection from qualities the shared quality matcher
/// evaluates (`card_facts/characteristics.rs`).
pub(in crate::engine) fn protection_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("protection") && protection_qualities_supported(&value["from"])
}

/// CR 702.21a: the targeting player pays the Ward cost as the trigger
/// resolves, so a written cost sequence (`Ward—Sacrifice a creature and pay
/// 2 life.`) is the one resolution `CostProgram` an `unless` payment uses.
pub(in crate::engine) fn ward_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("ward")
        && (cost_supported(&value["cost"])
            || super::super::resolution_costs::cost_program_supported(&value["cost"]))
}

pub(in crate::engine) fn conditional_flash_ability_supported(value: &Value) -> bool {
    (value_kind(value) == Some("flashIfControls") && card_filter_supported(&value["where"]))
        || (value_kind(value) == Some("flashIfGraveyardThreshold")
            && card_filter_supported(&value["where"])
            && integer_value(&value["minimum"]).is_some_and(|minimum| minimum > 0))
}

pub(in crate::engine) fn paradigm_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("paradigm") && value["spellName"].is_string()
}

/// A hand activated ability of the cycling class: cycling whose cost is not
/// mana alone (`Cycling—Pay 2 life`, CR 702.29a), lowered as an ordinary
/// activated ability that discards its own card.
pub(in crate::engine) fn cycling_activation(rule: &Value) -> bool {
    value_kind(rule) == Some("activatedAbility")
        && rule["abilityClass"].as_str() == Some("cycling")
        && rule["activationZone"].as_str() == Some("hand")
}

pub(in crate::engine) fn cycling_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("cycling")
        && cost_supported(&value["cost"])
        && value["activationZone"].as_str() == Some("hand")
        && value["costs"]
            .as_array()
            .is_some_and(|costs| costs.len() == 1 && costs.iter().all(cost_supported))
        && value["effects"].as_array().is_some_and(|effects| {
            effects.len() == 1
                && value_kind(&effects[0]) == Some("drawCards")
                && player_reference_supported(&effects[0]["player"])
                && integer_value(&effects[0]["count"]) == Some(1)
        })
}

pub(in crate::engine) fn kicker_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("kicker")
        && (cost_supported(&value["cost"])
            || value["costs"]
                .as_array()
                .is_some_and(|costs| costs.len() >= 2 && costs.iter().all(cost_supported)))
        // CR 702.33c: a multikicker repeats one mana cost.
        && (!value["repeatable"].as_bool().unwrap_or(false)
            || (value_kind(&value["cost"]) == Some("payMana") && value["costs"].is_null()))
}

pub(in crate::engine) fn escalate_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("escalate") && cost_supported(&value["cost"])
}

pub(in crate::engine) fn companion_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("companion")
        && match value_kind(&value["deckCondition"]) {
            Some("minimumDeckSizeExtra") => {
                integer_value(&value["deckCondition"]["count"]).is_some_and(|count| count >= 0)
            }
            Some("noRepeatedManaSymbol") => true,
            // CR 702.139a: the names of the starting-deck cards in `where`
            // are pairwise different; `where` is a static card filter.
            Some("distinctCardNames") => {
                value["deckCondition"]["where"].is_null()
                    || card_filter_supported(&value["deckCondition"]["where"])
            }
            // CR 702.139a-b: every starting-deck card in `where` matches
            // `satisfies`; both are static card filters.
            Some("everyStartingDeckCard") => {
                (value["deckCondition"]["where"].is_null()
                    || card_filter_supported(&value["deckCondition"]["where"]))
                    && card_filter_supported(&value["deckCondition"]["satisfies"])
            }
            _ => false,
        }
        && value_kind(&value["acquisitionCost"]) == Some("payMana")
        && cost_supported(&value["acquisitionCost"])
        && value_kind(&value["timing"]) == Some("sorceryTiming")
}

pub(in crate::engine) fn splice_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("splice")
        && card_filter_supported(&value["onto"])
        && matches!(
            value_kind(&value["cost"]),
            Some("payMana" | "payLife" | "sacrificePermanent" | "discardCard" | "tap")
        )
        && cost_supported(&value["cost"])
}

pub(in crate::engine) fn paid_hand_keyword_supported(value: &Value, expected_kind: &str) -> bool {
    value_kind(value) == Some(expected_kind) && cost_supported(&value["cost"])
}

pub(in crate::engine) fn typecycling_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("typecycling")
        && cost_supported(&value["cost"])
        && value["activationZone"].as_str() == Some("hand")
        && value["costs"]
            .as_array()
            .is_some_and(|costs| costs.len() == 1 && costs.iter().all(cost_supported))
        && card_filter_supported(&value["where"])
        && value["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

pub(in crate::engine) fn equip_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("equip")
        && value["costs"]
            .as_array()
            .is_some_and(|costs| !costs.is_empty() && costs.iter().all(cost_supported))
        && value.get("where").is_none_or(card_filter_supported)
        && equip_cost::equip_reduction_supported(value)
        && value
            .get("targetCounterCostReduction")
            .is_none_or(|reduction| {
                reduction["counter"].is_string()
                    && integer_value(&reduction["amountPerCounter"])
                        .is_some_and(|amount| amount > 0)
            })
}

pub(in crate::engine) fn offspring_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("offspring")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        && !value["repeatable"].as_bool().unwrap_or(false)
        && value_kind(&value["trigger"]["event"]) == Some("enterBattlefield")
        && value_kind(&value["trigger"]["event"]["object"]) == Some("self")
        && value_kind(&value["trigger"]["condition"]) == Some("offspringCostWasPaid")
        && value["trigger"]["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

pub(in crate::engine) fn gift_ability_supported(value: &Value) -> bool {
    (value_kind(value) == Some("giftCard") && value["optional"].as_bool() == Some(true))
        || (value_kind(value) == Some("gift")
            && value["optional"].as_bool() == Some(true)
            && value["effects"]
                .as_array()
                .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported)))
}

pub(in crate::engine) fn replicate_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("replicate")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        && value["repeatable"].as_bool().unwrap_or(false)
}

pub(in crate::engine) fn plot_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("plot")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn suspend_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("suspend")
        && integer_value(&value["timeCounters"]).is_some_and(|count| count > 0)
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn foretell_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("foretell")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        && value_kind(&value["exileCost"]) == Some("payMana")
        && value["exileCost"]["manaCost"].as_str() == Some("{2}")
}

pub(in crate::engine) fn waterbend_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("waterbend")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        && value["optional"].is_boolean()
}

pub(in crate::engine) fn awaken_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("awaken")
        && integer_value(&value["count"]).is_some_and(|count| count > 0)
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

/// The printed keyword abilities of `card`: one rule per keyword, or a
/// keyword line grouping several (`Convoke, delve`).
pub(in crate::engine) fn printed_keyword_abilities(
    card: &CardDefinition,
) -> impl Iterator<Item = &Value> {
    card.printed_rules()
        .iter()
        .flat_map(|rule| match value_kind(rule) {
            Some("keywordAbility") => std::slice::from_ref(&rule["ability"]),
            Some("keywordAbilityGroup") => {
                rule["abilities"].as_array().map_or(&[][..], Vec::as_slice)
            }
            _ => &[],
        })
}

pub(in crate::engine) fn convoke_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("convoke")
}

pub(in crate::engine) fn improvise_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("improvise")
}

pub(in crate::engine) fn teamwork_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("teamwork")
        && integer_value(&value["minimumPower"]).is_some_and(|power| power > 0)
}

pub(in crate::engine) fn miracle_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("miracle")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn fuse_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("fuse")
}

pub(in crate::engine) fn morph_ability_supported(value: &Value) -> bool {
    keyword_programs::is_face_down_casting_keyword(value)
        && ((value_kind(&value["cost"]) == Some("payMana")
            && value["cost"]["manaCost"]
                .as_str()
                .is_some_and(|cost| parse_mana_requirement(cost).is_some()))
            // CR 702.37e: a nonmana cost is the shared resolution cost
            // program paid by the special action (`face_up_cost.rs`).
            || super::super::resolution_costs::cost_program_supported(&value["cost"]))
        && value["putCounterWhenTurnedFaceUp"].is_boolean()
}

pub(in crate::engine) fn prototype_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("prototype")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
        && integer_value(&value["power"]).is_some_and(|power| power >= 0)
        && integer_value(&value["toughness"]).is_some_and(|toughness| toughness > 0)
}

/// The `reduction` of a graveyard-cast cost that is lowered by the power of
/// one untapped creature the caster taps (CR 702.180a).
pub(in crate::engine) const HARMONIZE_REDUCTION: &str = "tappedCreaturePower";

pub(in crate::engine) fn flashback_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("flashback")
        // The one reduction a graveyard-cast cost states: the power of a
        // creature tapped for it (harmonize, CR 702.180a).
        && value
            .get("reduction")
            .is_none_or(|reduction| reduction.as_str() == Some(HARMONIZE_REDUCTION))
        && (matches!(
            value_kind(&value["cost"]),
            Some("payMana" | "payLife" | "sacrificePermanent" | "discardCard" | "tap")
        ) && cost_supported(&value["cost"])
            || value_kind(&value["cost"]) == Some("compositeCost")
                && value["cost"]["costs"].as_array().is_some_and(|costs| {
                    costs.len() >= 2
                        && costs.iter().all(|cost| {
                            cost_supported(cost)
                                || (value_kind(cost) == Some("returnPermanentToOwnersHand")
                                    && card_filter_supported(&cost["where"]))
                        })
                }))
}

pub(in crate::engine) fn dredge_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("dredge")
        && integer_value(&value["count"]).is_some_and(|count| count > 0)
}

pub(in crate::engine) fn blitz_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("blitz")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn dash_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("dash")
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn mayhem_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("mayhem")
        && value
            .get("cost")
            .is_none_or(|cost| value_kind(cost) == Some("payMana") && cost_supported(cost))
}

pub(in crate::engine) fn escape_ability_supported(value: &Value) -> bool {
    keyword_programs::escape_ability_supported(value)
}

pub(in crate::engine) fn impending_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("impending")
        && integer_value(&value["timeCounters"]).is_some_and(|count| count > 0)
        && value_kind(&value["cost"]) == Some("payMana")
        && value["cost"]["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_requirement(cost).is_some())
}

pub(in crate::engine) fn keyword_rule_supported(rule: &Value) -> bool {
    match value_kind(rule) {
        Some("keywordAbility") => {
            keyword_kind_supported(&rule["ability"])
                || crate::engine::pregame_actions::opening_hand_action_supported(&rule["ability"])
                || ward_ability_supported(&rule["ability"])
                || protection_ability_supported(&rule["ability"])
                || keyword_programs::hexproof_from_supported(&rule["ability"])
                || keyword_programs::entwine_ability_supported(&rule["ability"])
                || conditional_flash_ability_supported(&rule["ability"])
                || cycling_ability_supported(&rule["ability"])
                || kicker_ability_supported(&rule["ability"])
                || escalate_ability_supported(&rule["ability"])
                || companion_ability_supported(&rule["ability"])
                || deck_construction_keywords::deck_construction_keyword_supported(&rule["ability"])
                || splice_ability_supported(&rule["ability"])
                || impending_ability_supported(&rule["ability"])
                || offspring_ability_supported(&rule["ability"])
                || gift_ability_supported(&rule["ability"])
                || sacrifice_creature_alternative_cost_supported(&rule["ability"])
                || alternative_cost_supported(&rule["ability"])
                || replicate_ability_supported(&rule["ability"])
                || plot_ability_supported(&rule["ability"])
                || foretell_ability_supported(&rule["ability"])
                || waterbend_ability_supported(&rule["ability"])
                || awaken_ability_supported(&rule["ability"])
                || convoke_ability_supported(&rule["ability"])
                || improvise_ability_supported(&rule["ability"])
                || teamwork_ability_supported(&rule["ability"])
                || fuse_ability_supported(&rule["ability"])
                || morph_ability_supported(&rule["ability"])
                || prototype_ability_supported(&rule["ability"])
                || dredge_ability_supported(&rule["ability"])
                || flashback_ability_supported(&rule["ability"])
                || rebound::rebound_ability_supported(&rule["ability"])
                || suspend_ability_supported(&rule["ability"])
                || mayhem_ability_supported(&rule["ability"])
                || keyword_programs::madness_ability_supported(&rule["ability"])
                || miracle_ability_supported(&rule["ability"])
                || keyword_programs::aftermath_ability_supported(&rule["ability"])
                || keyword_programs::disturb_ability_supported(&rule["ability"])
                || keyword_programs::casualty_ability_supported(&rule["ability"])
                || value_kind(&rule["ability"]) == Some("graveyardCastWithDiscard")
                || escape_ability_supported(&rule["ability"])
                || blitz_ability_supported(&rule["ability"])
                || dash_ability_supported(&rule["ability"])
                || paradigm_ability_supported(&rule["ability"])
                || paid_hand_keyword_supported(&rule["ability"], "warp")
                || paid_hand_keyword_supported(&rule["ability"], "basicLandcycling")
                || typecycling_ability_supported(&rule["ability"])
                || equip_ability_supported(&rule["ability"])
                || (value_kind(&rule["ability"]) == Some("annihilator")
                    && integer_value(&rule["ability"]["quantity"])
                        .is_some_and(|quantity| quantity > 0))
                || (value_kind(&rule["ability"]) == Some("bestow")
                    && rule["ability"]["manaCost"]
                        .as_str()
                        .is_some_and(|cost| parse_mana_requirement(cost).is_some())
                    && keyword_actions::bestow_additional_costs_supported(&rule["ability"]))
                || matches!(
                    value_kind(&rule["ability"]),
                    Some(
                        "ascend"
                            | "companionGameRule"
                            | "conspire"
                            | "cascade"
                            | "storm"
                            | "gravestorm"
                            | "undying"
                            | "persist"
                            | "enchant"
                    )
                )
        }
        Some("keywordAbilityGroup") => rule["abilities"].as_array().is_some_and(|abilities| {
            !abilities.is_empty()
                && abilities.iter().all(|ability| {
                    keyword_kind_supported(ability)
                        || ward_ability_supported(ability)
                        || convoke_ability_supported(ability)
                        || improvise_ability_supported(ability)
                        || matches!(value_kind(ability), Some("cascade"))
                        || protection_ability_supported(ability)
                        || keyword_programs::hexproof_from_supported(ability)
                        || (value_kind(ability) == Some("annihilator")
                            && integer_value(&ability["quantity"])
                                .is_some_and(|quantity| quantity > 0))
                })
        }),
        Some(
            "cantBlock" | "devoid" | "defender" | "doubleStrike" | "firstStrike" | "flash"
            | "flying" | "haste" | "hexproof" | "indestructible" | "menace" | "prowess" | "reach"
            | "shroud" | "trample" | "vigilance",
        ) => true,
        Some("annihilator") => {
            integer_value(&rule["quantity"]).is_some_and(|quantity| quantity > 0)
        }
        Some("firebending") => keyword_kind_supported(rule),
        _ => false,
    }
}
