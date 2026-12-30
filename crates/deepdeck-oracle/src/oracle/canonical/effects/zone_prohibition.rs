use super::super::*;
use crate::oracle::{
    characteristic_vocabulary::type_line_has_permanent_card_type, syntax::AbilityInput,
};

pub(in crate::oracle::canonical) enum ZoneProhibitionProgramAttempt {
    Parsed(CanonicalRuleDraft),
    NotClaimed,
    Failed(MachineFailure),
}

// The existing domain lowerer erases a bare card/spell identity. It does not
// yet represent TRUE beneath OR or NOT. Keep that historical contract bounded
// instead of turning a universal branch into a narrower filter.
fn is_unfiltered_domain(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::ObjectKind(_) => true,
        ObjectPredicate::Intersection(children) => children.iter().all(is_unfiltered_domain),
        _ => false,
    }
}
pub(in crate::oracle::canonical) fn domain_filter_is_representable(
    predicate: &ObjectPredicate,
) -> bool {
    match predicate {
        ObjectPredicate::Union(children) => children
            .iter()
            .all(|child| !is_unfiltered_domain(child) && domain_filter_is_representable(child)),
        ObjectPredicate::Not(child) => {
            !is_unfiltered_domain(child) && domain_filter_is_representable(child)
        }
        ObjectPredicate::Intersection(children) => {
            children.iter().all(domain_filter_is_representable)
        }
        _ => true,
    }
}
pub(in crate::oracle::canonical) fn try_parse_promoted_zone_prohibition(
    input: &AbilityInput<'_>,
) -> ZoneProhibitionProgramAttempt {
    let mut cursor = OracleTokenCursor::new("static-zone-prohibition", input.tokens);
    let node = match try_recognize_zone_prohibition(&mut cursor) {
        ZoneProhibitionAttempt::Parsed(node) => node,
        ZoneProhibitionAttempt::NotClaimed | ZoneProhibitionAttempt::UnsupportedEnvelope(_) => {
            return ZoneProhibitionProgramAttempt::NotClaimed;
        }
        ZoneProhibitionAttempt::Failed(failure) => {
            return ZoneProhibitionProgramAttempt::Failed(failure);
        }
    };
    match lower_zone_prohibition(&mut cursor, node, input.face_type_line) {
        Ok(draft) => ZoneProhibitionProgramAttempt::Parsed(draft),
        Err(failure) => ZoneProhibitionProgramAttempt::Failed(failure),
    }
}
fn lower_zone_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    node: ZoneProhibitionNode,
    type_line: &str,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("static.zone-prohibition.source-context");
    cursor.require(
        type_line_has_permanent_card_type(type_line),
        "a permanent source face",
    )?;
    let modifier = match node {
        ZoneProhibitionNode::Cast {
            players,
            spells,
            zones,
        } => lower_cast_zone_prohibition(cursor, players, &spells, zones)?,
        ZoneProhibitionNode::Enter { cards, zones } => {
            cursor.enter("static.zone-prohibition.entry.filter-support");
            cursor.require(
                domain_filter_is_representable(&cards.predicate),
                "a filter whose Boolean branches preserve the shared domain lowerer's identities",
            )?;
            cursor.enter("static.zone-prohibition.entry.owners");
            cursor.require(
                cards.controller.is_none(),
                "an unqualified card population across the listed zones",
            )?;
            cursor.enter("static.zone-prohibition.entry.zones");
            cursor.require(
                zones
                    .iter()
                    .all(|z| matches!(z, CardZoneName::Graveyard | CardZoneName::Library)),
                "graveyard or library entry zones; other entry families remain explicitly capped",
            )?;
            json!({"kind":"prohibitEnterBattlefieldFromZones","zones":zones.into_iter().map(CardZoneName::ir_name).collect::<Vec<_>>(),"where":lower_card_object_predicate(&cards.predicate)})
        }
    };
    Ok(draft(
        json!({"kind":"staticAbility","source":self_ref(),"activeWhile":active_while_battlefield(),"modifiers":[modifier]}),
        &[
            "Compose a typed card/spell query, zone union and prohibition",
            "Preserve source-zone and player scope in an atomic modifier",
        ],
    ))
}

/// The `prohibitCastFromZones` modifier of one cast prohibition, printed as
/// a static ability or created for a lifetime (CR 101.2, 611.2a).
pub(in crate::oracle::canonical) fn lower_cast_zone_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    players: PlayerSetReferenceNode,
    spells: &SpellCastQueryNode,
    zones: CardZoneSetNode,
) -> MachineResult<Value> {
    cursor.enter("static.zone-prohibition.cast.filter-support");
    cursor.require(
        domain_filter_is_representable(&spells.predicate),
        "a filter whose Boolean branches preserve the shared domain lowerer's identities",
    )?;
    // CR 101.2: the prohibited players are a static population the
    // runtime evaluates against the caster.
    cursor.enter("static.zone-prohibition.cast.players");
    cursor.require(
        matches!(
            players,
            PlayerSetReferenceNode::EachPlayer
                | PlayerSetReferenceNode::OpponentsOfAbilityController
        ),
        "all players or the ability controller's opponents",
    )?;
    cursor.enter("static.zone-prohibition.cast.caster");
    cursor.require(
        spells.caster.is_none(),
        "a spell collection without an additional caster qualifier",
    )?;
    cursor.enter("static.zone-prohibition.cast.zones");
    let zones = lower_cast_zone_set(cursor, zones)?;
    Ok(
        json!({"kind":"prohibitCastFromZones","players":lower_player_set_reference(players),"zones":zones,"where":lower_spell_object_predicate(&spells.predicate).unwrap_or(Value::Null)}),
    )
}

/// The zones a cast prohibition names (CR 601.2a). A listed set keeps its
/// established zone names and excludes the hand, whose casting the
/// prohibition would make the whole game's; a complement is the typed set
/// `allZonesExcept`. `their` names the zone of each prohibited caster
/// (`Your opponents can't cast spells from anywhere other than their
/// hands`), lowered as the `caster` holder the runtime compares with the
/// casting player; `your` would name the ability controller's own zone and
/// is refused, as is a personal zone without a holder.
fn lower_cast_zone_set(
    cursor: &mut OracleTokenCursor<'_>,
    zones: CardZoneSetNode,
) -> MachineResult<Value> {
    match zones {
        CardZoneSetNode::Listed(zones) => {
            cursor.require(
                zones.iter().all(|z| !matches!(z, CardZoneName::Hand)),
                "graveyard, library or exile casting zones",
            )?;
            Ok(json!(
                zones
                    .into_iter()
                    .map(CardZoneName::ir_name)
                    .collect::<Vec<_>>()
            ))
        }
        CardZoneSetNode::AllExcept(complement) => {
            cursor.enter("static.zone-prohibition.cast.zone-complement");
            cursor.require(
                complement.excluded == [CardZoneName::Hand]
                    && complement.holder == ZoneHolderWord::Their,
                "`anywhere other than their hands`: the casting players' own hands",
            )?;
            Ok(json!({
                "kind": "allZonesExcept",
                "zones": ["hand"],
                "holder": "caster",
            }))
        }
    }
}

#[cfg(test)]
#[path = "zone_prohibition_tests.rs"]
mod tests;
