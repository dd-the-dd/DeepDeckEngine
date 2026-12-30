use super::super::*;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn claims_promoted_enchant_family(
    input: &AbilityInput<'_>,
) -> bool {
    input
        .tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("enchant"))
}

fn face_is_aura(type_line: &str) -> bool {
    type_line
        .split(|character: char| !character.is_alphabetic())
        .any(|word| word == "Aura")
}

pub(in crate::oracle::canonical) fn parse_promoted_enchant(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-enchant", input.tokens);
    let enchant = recognize_enchant_keyword(&mut cursor, face_is_aura(input.face_type_line))?;
    if let Some((owner, zone)) = enchant.zone {
        cursor.require(
            !enchant.linked_to_source,
            "a linked Aura restriction on the battlefield",
        )?;
        return lower_card_zone_enchant(&mut cursor, &enchant.object, owner, zone);
    }
    let (_, candidates) = lower_target_selector_candidates(&enchant.object)
        .ok_or_else(|| cursor.fail("a lowerable permanent object restriction"))?;
    if matches!(enchant.object, TargetSelector::Player(_)) {
        // CR 702.5d: the player candidates the Aura spell targets and the
        // Aura may stay attached to.
        return Ok(draft(
            json!({
                "kind": "keywordAbility",
                "source": self_ref(),
                "ability": { "kind": "enchant", "players": candidates },
            }),
            &[
                "Recognize the Enchant keyword independently of any card name",
                "Delegate the restriction to the shared target-slot player query",
                "Lower to the player candidate shape the engine reads for Aura targets",
            ],
        ));
    }
    // A null restriction is only the bare `permanent` head; any other
    // predicate that failed to lower must not become an unrestricted Aura.
    if candidates["where"].is_null() {
        let (TargetSelector::Object(predicate)
        | TargetSelector::ControlledObject { predicate, .. }) = &enchant.object
        else {
            return Err(cursor.fail("a permanent object restriction"));
        };
        cursor.require(
            matches!(
                predicate,
                SelectorPredicate::ObjectKind(ObjectKind::Permanent)
            ),
            "a lowerable permanent object restriction",
        )?;
    }
    // The engine reads exactly `where` and the optional `controller` when it
    // declares the Aura spell's target, attaches it on resolution and applies
    // the state-based action for an illegally attached Aura.
    let mut ability = json!({"kind": "enchant", "where": candidates["where"]});
    if let Some(controller) = candidates.get("controller") {
        ability["controller"] = controller.clone();
    }
    if enchant.linked_to_source {
        // CR 607.2a: the engine checks the attachment against the object the
        // source's own linked ability recorded.
        ability["linkedToSource"] = json!(true);
    }
    Ok(draft(
        json!({"kind": "keywordAbility", "source": self_ref(), "ability": ability}),
        &[
            "Recognize the Enchant keyword independently of any card name",
            "Delegate the restriction to the shared target-slot object query",
            "Lower to the permanent candidate shape the engine reads for Aura targets",
        ],
    ))
}

/// `Enchant creature card in a graveyard` (CR 303.4a, 115.1c): the Aura
/// spell targets a card in that zone and enters attached to it. The engine
/// reads `zone`, `where` and the optional `owner` as the card candidates of
/// the Aura target and of its attachment legality (CR 704.5m).
fn lower_card_zone_enchant(
    cursor: &mut OracleTokenCursor<'_>,
    object: &TargetSelector,
    owner: CardTargetZoneOwner,
    zone: CardZoneName,
) -> MachineResult<CanonicalRuleDraft> {
    let TargetSelector::Object(predicate) = object else {
        return Err(cursor.fail("a card-domain Aura restriction"));
    };
    cursor.require(
        zone == CardZoneName::Graveyard,
        "a proved graveyard enchant domain",
    )?;
    cursor.require(
        crate::oracle::canonical::effects::domain_filter_is_representable(predicate),
        "an Aura card restriction preserving Boolean domain identities",
    )?;
    let zone = match owner {
        CardTargetZoneOwner::Player(LocalPlayerReference::Controller) => graveyard(controller()),
        CardTargetZoneOwner::AnyPlayer
        | CardTargetZoneOwner::OnePlayer
        | CardTargetZoneOwner::Opponent => json!({"kind": "anyGraveyard"}),
        CardTargetZoneOwner::Player(_) | CardTargetZoneOwner::TargetPlayer(_) => {
            return Err(cursor.fail("an Aura card zone owned by the controller or any player"));
        }
    };
    let mut ability = json!({
        "kind": "enchant",
        "zone": zone,
        "where": lower_card_object_predicate(predicate),
    });
    if owner == CardTargetZoneOwner::Opponent {
        ability["owner"] = json!({"kind": "opponentsOf", "player": controller()});
    }
    Ok(draft(
        json!({"kind": "keywordAbility", "source": self_ref(), "ability": ability}),
        &[
            "Recognize the Enchant keyword independently of any card name",
            "Delegate the card restriction and its zone to the shared card-origin reader",
            "Lower to the card candidate shape the engine reads for Aura targets",
        ],
    ))
}

#[cfg(test)]
#[path = "enchant_native_tests.rs"]
mod tests;
