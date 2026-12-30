use super::super::*;

pub(in crate::engine) fn object_expression_supported(expression: &Value) -> bool {
    match value_kind(expression) {
        Some("attachedObject") => value_kind(&expression["attachment"]) == Some("self"),
        Some("boundObjects") => expression["binding"].is_string(),
        Some("cardsDrawnThisTurn") => {
            player_reference_supported(&expression["player"])
                && value_kind(&expression["zone"]) == Some("hand")
                && player_reference_supported(&expression["zone"]["player"])
        }
        Some("cardsExiledWithSource") => linked_exile_owner_supported(expression),
        Some("triggeringCard") => true,
        Some("cardsInZone") => {
            matches!(
                value_kind(&expression["zone"]),
                Some("graveyard" | "hand" | "exile" | "library" | "commandZone")
            ) && player_query::zone_holders_supported(&expression["zone"])
                && expression.get("where").is_none_or(|predicate| {
                    // The card-zone domain evaluates definition data only
                    // (runtime_collections); a battlefield-state atom there
                    // is refused here, not at resolution. A characteristic
                    // share is prepared on its anchor, then read on each
                    // card's definition (`prepared_card_atoms`).
                    // Instance status (`with a void counter on it`, `face-up`
                    // in exile) is bound per candidate card (CR 122.1, 406.3).
                    (prepared_card_atoms::card_filter_with_prepared_atoms_supported(predicate)
                        || object_predicate_eval::card_filter_with_instance_status_supported(
                            predicate,
                        ))
                        && object_predicate::try_map_predicate_leaves(predicate, 0, &mut |leaf| {
                            if card_selection::card_zone_query_atom_supported(leaf)
                                || prepared_card_atoms::prepared_card_atom_supported(leaf)
                            {
                                Ok(leaf.clone())
                            } else {
                                Err(EngineError::new("not a definition atom"))
                            }
                        })
                        .is_ok()
                })
        }
        Some("chosenTargets" | "chosenObjects") => expression["id"].is_string(),
        Some("decisionResult") => expression["decisionId"].is_string(),
        Some("eachPermanent") => {
            !(expression.get("player").is_some() && expression.get("players").is_some())
                && expression
                    .get("players")
                    .is_none_or(player_query::population_supported)
                && expression
                    .get("player")
                    .is_none_or(player_query::population_supported)
                // The battlefield domain evaluates permanent state (counters).
                && expression.get("where").is_none_or(permanent_filter_supported)
                && expression
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
                && expression
                    .get("excludeSourceController")
                    .is_none_or(Value::is_boolean)
                && expression
                    .get("exclude")
                    .is_none_or(object_expression_supported)
        }
        Some("filterObjects") => {
            object_expression_supported(&expression["objects"])
                && prepared_card_atoms::card_filter_with_prepared_atoms_supported(
                    &expression["where"],
                )
        }
        Some("graveyardEndCards") => graveyard_position::graveyard_end_cards_supported(expression),
        Some("libraryTopCards") => card_selection::library_top_cards_supported(expression),
        Some("libraryCardsExceptEnd") => GameEngine::library_cards_except_end_supported(expression),
        Some("opponentsOf") => player_reference_supported(&expression["player"]),
        Some("referencedObject") => referenced_object::referenced_object_supported(expression),
        Some("self" | "abilitySource") => true,
        Some("setDifference") => {
            object_expression_supported(&expression["left"])
                && object_expression_supported(&expression["right"])
        }
        // A member may be a battlefield collection related to another
        // object (`target creature and all Auras attached to it`): the shared
        // runtime collection prepares its relation before matching.
        Some("union") => expression["sets"].as_array().is_some_and(|sets| {
            !sets.is_empty()
                && sets.iter().all(|set| {
                    object_expression_supported(set)
                        || object_relation_eval::related_collection_supported(set)
                })
        }),
        _ => false,
    }
}

pub(in crate::engine) fn object_collection_expression_supported(expression: &Value) -> bool {
    matches!(
        value_kind(expression),
        Some(
            "chosenTargets"
                | "chosenObjects"
                | "eachPermanent"
                | "boundObjects"
                | "decisionResult"
                | "setDifference"
                | "filterObjects"
                | "cardsInZone"
                | "cardsDrawnThisTurn"
                | "union"
        )
    ) && object_expression_supported(expression)
}

/// `cards you own exiled with SOURCE` (CR 607.2a, 108.3): the linked set,
/// optionally only the cards the ability's controller owns.
pub(in crate::engine) fn linked_exile_owner_supported(cards: &Value) -> bool {
    cards.get("owner").is_none_or(|owner| {
        value_kind(owner) == Some("controllerOf") && value_kind(&owner["object"]) == Some("self")
    })
}

pub(in crate::engine) fn library_zone_supported(zone: &Value) -> bool {
    value_kind(zone) == Some("library") && player_reference_supported(&zone["player"])
}

pub(in crate::engine) fn card_choice_candidates_supported(candidates: &Value) -> bool {
    let candidates = &source_bound_operands::with_placeholder_bindings(candidates);
    if value_kind(candidates) != Some("cards") {
        return false;
    }
    let zone_supported = match value_kind(&candidates["zone"]) {
        Some("library" | "graveyard" | "exile" | "hand") => {
            player_reference_supported(&candidates["zone"]["player"])
        }
        Some("outsideGame") => true,
        _ => false,
    };
    let filter_supported = match value_kind(&candidates["where"]) {
        Some("ownedBy") => player_reference_supported(&candidates["where"]["player"]),
        _ => {
            card_filter_supported(&candidates["where"])
                || object_predicate_eval::resolution_card_share_filter_supported(
                    &candidates["where"],
                )
                // `a face-up artifact card you own in exile` (CR 406.3): the
                // candidate enumeration binds each card's instance status.
                || object_predicate_eval::card_filter_with_instance_status_supported(
                    &candidates["where"],
                )
        }
    };
    zone_supported && filter_supported
}

/// CR 702.5a / 303.4a: the candidate set an `enchant` keyword ability allows,
/// shared by Aura-spell target declaration, resolution legality and the
/// state-based action for an illegally attached Aura.
pub(in crate::engine) fn enchant_candidates_shape(enchant_ability: &Value) -> Value {
    // `Enchant player|opponent` (CR 702.5d): the player candidates.
    if let Some(players) = enchant_ability.get("players") {
        return players.clone();
    }
    if enchant_ability.get("zone").is_some() {
        let mut candidates = json!({
            "kind": "cards",
            "zone": enchant_ability["zone"].clone(),
            "where": enchant_ability["where"].clone(),
        });
        // `in an opponent's graveyard`: cards an opponent owns.
        if let Some(owner) = enchant_ability.get("owner") {
            candidates["owner"] = owner.clone();
        }
        candidates
    } else {
        let mut candidates = json!({
            "kind": "permanents",
            "where": enchant_ability["where"].clone(),
        });
        if enchant_ability.get("controller").is_some() {
            candidates["controller"] = enchant_ability["controller"].clone();
        }
        candidates
    }
}

pub(in crate::engine) fn target_candidates_supported(candidates: &Value) -> bool {
    let candidates = &candidate_numeric_operands::with_amount_placeholders(
        &source_bound_operands::with_placeholder_bindings(candidates),
    );
    match value_kind(candidates) {
        Some("cards") => {
            (value_kind(&candidates["zone"]) == Some("anyGraveyard")
                || matches!(
                    value_kind(&candidates["zone"]),
                    Some("graveyard" | "exile" | "hand")
                ) && player_reference_supported(&candidates["zone"]["player"]))
                && card_filter_supported(&candidates["where"])
                && candidates
                    .get("owner")
                    .is_none_or(player_reference_supported)
                && candidates
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
        }
        Some("permanents") => {
            object_relation_eval::target_filter_supported_with_relations(&candidates["where"])
                && candidates.get("controller").is_none_or(|controller| {
                    player_reference_supported(controller)
                        || (value_kind(controller) == Some("opponentsOf")
                            && player_reference_supported(&controller["player"]))
                        || player_complement_reference_supported(controller)
                })
                && candidates
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
                && candidates
                    .get("exclude")
                    .is_none_or(target_reference_supported)
                && candidates
                    .get("excludeInstanceId")
                    .is_none_or(Value::is_string)
                && candidates
                    .get("ownership")
                    .is_none_or(|value| matches!(value.as_str(), Some("owned" | "notOwned")))
                && candidates
                    .get("ignoreTargetingRestrictions")
                    .is_none_or(Value::is_boolean)
                && candidates
                    .get("uniqueNameAmongController")
                    .is_none_or(Value::is_boolean)
        }
        Some("players") => player_query::player_candidate_restriction_supported(candidates),
        Some("anyTarget") => true,
        Some("spells") => {
            candidates
                .get("where")
                .is_none_or(object_predicate_eval::spell_candidate_filter_supported)
                && candidates.get("controller").is_none_or(|controller| {
                    player_reference_supported(controller)
                        || player_complement_reference_supported(controller)
                })
                && candidates.get("singleTarget").is_none_or(Value::is_boolean)
                && candidates
                    .get("includeAbilities")
                    .is_none_or(Value::is_boolean)
                && candidates
                    .get("targetingControllerOrPermanent")
                    .is_none_or(Value::is_boolean)
                && candidates
                    .get("targetingControlledPermanentWhere")
                    .is_none_or(card_filter_supported)
        }
        Some("stackItems") => {
            object_predicate::stack_item_candidate_filter_supported(&candidates["where"])
                && candidates.get("singleTarget").is_none_or(Value::is_boolean)
                && candidates.get("controller").is_none_or(|controller| {
                    player_reference_supported(controller)
                        || player_complement_reference_supported(controller)
                })
        }
        Some("stackObjects") => stack_filter_supported(&candidates["where"]),
        Some("union") => candidates["sets"]
            .as_array()
            .is_some_and(|sets| !sets.is_empty() && sets.iter().all(target_candidates_supported)),
        _ => false,
    }
}

pub(in crate::engine) fn target_reference_supported(reference: &Value) -> bool {
    matches!(
        value_kind(reference),
        Some("triggeringPermanent" | "triggeringStackObject" | "cardExiledWithSource")
    ) || (matches!(
        value_kind(reference),
        Some("chosenTarget" | "chosenObject" | "boundValue")
    ) && reference["id"].is_string())
        || (matches!(
            value_kind(reference),
            Some("boundObject" | "singleBoundObject")
        ) && reference["binding"].is_string())
        || value_kind(reference) == Some("blockingPermanent")
        // The grantor of a granted quoted ability (`granting_source.rs`).
        || value_kind(reference) == Some("grantingSource")
        || value_kind(reference) == Some("combatCounterpart")
        || (value_kind(reference) == Some("linkedObject")
            && value_kind(&reference["source"]) == Some("self"))
        || (value_kind(reference) == Some("attachedPermanent")
            && value_kind(&reference["attachment"]) == Some("self"))
        || damage_execution::attacked_recipient_reference_supported(reference)
        // The entering permanent an entry trigger observed, resolved by
        // `resolve_target` while it is that incarnation (CR 400.7).
        || entry_observation::observed_object_reference_supported(reference)
}

pub(in crate::engine) fn player_reference_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("abilityController") => true,
        Some("chosenTarget" | "chosenObject" | "boundValue") => reference["id"].is_string(),
        Some("controllerOf" | "ownerOf") => {
            matches!(
                value_kind(&reference["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&reference["object"])
                // The one controller of a declared target set (CR 108.4):
                // `declared_set_controller`; a set has no one owner.
                || (value_kind(reference) == Some("controllerOf")
                    && value_kind(&reference["object"]) == Some("chosenTargets")
                    && reference["object"]["id"].is_string())
                // The observed entering object: live, else last known.
                || entry_observation::observed_object_reference_supported(&reference["object"])
        }
        Some("controllerOfAttachedPermanent") => {
            value_kind(&reference["attachment"]) == Some("self")
        }
        Some("controllerOfObject") => {
            object_context::object_context_reference_supported(&reference["object"])
        }
        Some("eachPlayer") => true,
        Some("filterPlayers") => {
            effect_domains::player_designations::filtered_players_supported(reference)
        }
        Some("opponentsOf") => player_reference_supported(&reference["player"]),
        // CR 102.3: every player but the named one, teammates included.
        Some("playersExcept") => player_complement_reference_supported(reference),
        Some("seatNeighbor") => {
            effect_domains::player_designations::seat_neighbor_supported(reference)
        }
        Some("triggeringPlayer") => true,
        // The controller a one-source damage record keeps (CR 120.1).
        Some("damageSourceController") => true,
        // The player whose turn it is (CR 102.1, 506.2).
        Some("activePlayer") => true,
        // The player the source stored as it entered (CR 614.12): the
        // printed reference, or the player once stored.
        Some("storedPlayer") => {
            reference["decisionId"].is_string() || reference["playerId"].is_string()
        }
        // The player the source Aura is attached to (CR 303.4).
        Some("enchantedPlayer") => value_kind(&reference["attachment"]) == Some("self"),
        _ => false,
    }
}

pub(in crate::engine) fn singular_player_reference_supported(reference: &Value) -> bool {
    !matches!(
        value_kind(reference),
        Some("eachPlayer" | "opponentsOf" | "playersExcept" | "filterPlayers")
    ) && player_reference_supported(reference)
}

/// `playersExcept`: every player but the ability's controller, or (`each
/// other player` after an event that records one player, CR 102.1) every
/// player but the triggering player.
pub(in crate::engine) fn player_complement_reference_supported(reference: &Value) -> bool {
    value_kind(reference) == Some("playersExcept")
        && match value_kind(&reference["player"]) {
            Some("abilityController" | "triggeringPlayer") => true,
            Some("controllerOf") => matches!(
                value_kind(&reference["player"]["object"]),
                Some("self" | "abilitySource")
            ),
            _ => false,
        }
}

pub(in crate::engine) fn player_set_reference_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("randomOpponentOf") => player_reference_supported(&reference["player"]),
        Some("randomPlayer") => true,
        _ => player_reference_supported(reference),
    }
}

pub(in crate::engine) fn permission_card_reference_supported(reference: &Value) -> bool {
    (matches!(
        value_kind(reference),
        Some("boundObject" | "singleBoundObject" | "boundObjects")
    ) && reference["binding"].is_string())
        || (value_kind(reference) == Some("decisionResult") && reference["decisionId"].is_string())
        || target_reference_supported(reference)
}

pub(in crate::engine) fn target_selection_constraint_supported(constraint: &Value) -> bool {
    match value_kind(constraint) {
        Some("distinctPermanentControllers") => true,
        Some("sameZoneOwner") => matches!(
            constraint["zone"].as_str(),
            Some("library" | "hand" | "graveyard" | "exile" | "sideboard" | "commandZone")
        ),
        Some("targetControllerMatchesTargetPlayer") => constraint["targetId"].is_string(),
        Some("zoneOwnerMatchesTargetController") => {
            matches!(
                constraint["zone"].as_str(),
                Some("library" | "hand" | "graveyard" | "exile" | "sideboard" | "commandZone")
            ) && constraint["targetId"].is_string()
        }
        kind if object_set_constraints::object_set_constraint_supported(kind) => true,
        Some("allOf") => object_predicate_eval::all_of_supported(
            constraint,
            target_selection_constraint_supported,
        ),
        Some("distinctCardNames") => true,
        Some("distinctValues" | "totalAtMost" | "sharedValue" | "equalValues") => {
            object_predicate_eval::set_constraint_supported(constraint)
        }
        Some("shareCardType") => true,
        _ => false,
    }
}

pub(in crate::engine) fn stored_decision_reference_supported(value: &Value) -> bool {
    value_kind(value) == Some("storedDecision")
        && value_kind(&value["object"]) == Some("self")
        && value["decisionId"].is_string()
}
