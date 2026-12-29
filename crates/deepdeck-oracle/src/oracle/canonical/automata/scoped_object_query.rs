//! Scoped access to the ordinary object query, independent of its consumer.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ScopedObjectQueryNode {
    pub domain: ObjectKind,
    pub objects: RelatedObjectQueryNode,
    pub zones: Vec<CardZoneName>,
    pub holders: Option<ZoneHolderQueryNode>,
    /// The query's source set is the departures of this turn instead of
    /// the objects now in `zones` (`creatures that died this turn`): no
    /// zone is read and `zones` is empty.
    pub departures: Option<DepartureHistory>,
}

/// The player a departure's relation names, relative to the ability
/// controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DeparturePlayer {
    AbilityController,
    OpponentOfAbilityController,
}

/// Which departures of this turn a query reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DepartureKind {
    /// `died`, `put into a graveyard from the battlefield` (CR 700.4).
    Died,
    /// `left the battlefield`, whatever zone the object went to (CR 603.6c).
    LeftBattlefield,
}

/// The departures of this turn a query reads (CR 700.4: an object dies when
/// it is put into a graveyard from the battlefield). The records keep the
/// last known characteristics of each object (CR 603.10a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DepartureHistory {
    pub kind: DepartureKind,
    /// `died|left the battlefield under your control`: the player who
    /// controlled it as it departed.
    pub controller: Option<DeparturePlayer>,
    /// `put into your graveyard`: the owner of the graveyard it went to,
    /// which is its owner (CR 404.2).
    pub graveyard_owner: Option<DeparturePlayer>,
}

impl ScopedObjectQueryNode {
    pub(in crate::oracle::canonical) fn uses_x(&self) -> bool {
        object_predicate_uses_x(&self.objects.objects.predicate)
    }

    pub(in crate::oracle::canonical) fn requires_target_binding(&self) -> bool {
        fn requires(predicate: &ObjectPredicate) -> bool {
            match predicate {
                ObjectPredicate::NumericComparison { right, .. } => right.requires_target_binding(),
                ObjectPredicate::Not(child) => requires(child),
                ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
                    children.iter().any(requires)
                }
                _ => false,
            }
        }
        requires(&self.objects.objects.predicate)
    }
}

/// The predicate child owns coordinated heads and object relationships. This
/// wrapper owns zone-holder access, not card ownership or a new filter language.
pub(in crate::oracle::canonical) fn recognize_scoped_object_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ScopedObjectQueryNode> {
    let mut objects = recognize_related_object_collection(cursor)?;
    cursor.require(
        !objects.objects.exclude_source,
        "a zone collection without a source exclusion",
    )?;
    cursor.enter("query.zone.relation");
    let (domain, zones, holders) = if cursor
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("on"))
    {
        cursor.consume_phrase(&["on", "the"])?;
        let zone = recognize_card_zone_atom(cursor)?;
        cursor.require(
            zone == CardZoneName::Battlefield,
            "the battlefield after this zone relation",
        )?;
        (ObjectKind::Permanent, vec![zone], None)
    } else {
        cursor.consume("in")?;
        if owned_exile_starts(cursor, objects.ownership) {
            let zones = recognize_owned_exile_zones(cursor)?;
            objects.ownership = None;
            let holder = ZoneHolderQueryNode::Player(LocalPlayerReference::Controller);
            (ObjectKind::Card, zones, Some(holder))
        } else {
            let holders = recognize_zone_holder_query(cursor)?;
            let zones = recognize_card_zone_list(cursor)?;
            (ObjectKind::Card, zones, Some(holders))
        }
    };
    if domain == ObjectKind::Card {
        // `cards in your hand with mana value 4 or greater`: the shared
        // postnominal list of the cards continues after their zone (CR
        // 400.1); a player relation there is no holder and fails.
        cursor.enter("query.zone.postnominal");
        objects.objects.predicate = continue_unrelated_predicate(
            cursor,
            ObjectQueryContext::ORDINARY,
            objects.objects.predicate,
            true,
        )?;
    }
    cursor.enter("query.zone.domain");
    cursor.require(
        objects.objects.predicate.is_in_domain(domain),
        "an explicit nominal domain appropriate to the query's actual zone",
    )?;
    cursor.require(
        crate::oracle::canonical::effects::domain_filter_is_representable(
            &objects.objects.predicate,
        ),
        "a Boolean query preserving its domain identities",
    )?;
    cursor.enter("query.zone.capability");
    cursor.require(
        zones.len() == 1 || zones == [CardZoneName::Exile, CardZoneName::Graveyard],
        "one zone operand supported by the current checked query consumer",
    )?;
    cursor.require(
        zones.iter().all(|zone| {
            matches!(
                zone,
                CardZoneName::Battlefield
                    | CardZoneName::Graveyard
                    | CardZoneName::Hand
                    | CardZoneName::Exile
                    | CardZoneName::Library
            )
        }),
        "a proved battlefield, graveyard, hand, exile or library query role",
    )?;
    // A controller is a live object relationship, not the player storing a
    // hand/graveyard. Do not reinterpret it as owner or holder.
    cursor.require(objects.objects.controller.is_none() && objects.ownership.is_none(),
        "a checked fact-bearing object relation for this query phase; holder is not controller or owner")?;
    if domain == ObjectKind::Card {
        cursor.enter("query.card-count.predicate-capability");
        cursor.require(
            card_count_predicate_supported(&objects.objects.predicate),
            "a card-type Boolean predicate in this checked count consumer",
        )?;
    }
    Ok(ScopedObjectQueryNode {
        domain,
        objects,
        zones,
        holders,
        departures: None,
    })
}

/// `CARDS you own in exile`: the shared exile zone read through its cards'
/// owner (CR 108.3, 406.1). Lexical lookahead after `in`.
fn owned_exile_starts(
    cursor: &OracleTokenCursor<'_>,
    ownership: Option<ObjectOwnershipScope>,
) -> bool {
    ownership == Some(ObjectOwnershipScope::AbilityController)
        && cursor
            .peek()
            .is_some_and(|word| word.eq_ignore_ascii_case("exile"))
}

/// `exile [and in your graveyard]` after `CARDS you own in`. A graveyard
/// holds only cards its player owns (CR 404.2), so the ownership relation is
/// the holder of both zones.
fn recognize_owned_exile_zones(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<CardZoneName>> {
    cursor.enter("query.zone.owned-exile");
    cursor.consume("exile")?;
    let mut zones = vec![CardZoneName::Exile];
    let second = ["and", "in", "your"].iter().enumerate().all(|(at, word)| {
        cursor
            .peek_ahead(at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    });
    if second {
        cursor.enter("query.zone.owned-exile.graveyard");
        cursor.consume_phrase(&["and", "in", "your"])?;
        let zone = recognize_card_zone_atom(cursor)?;
        cursor.require(
            zone == CardZoneName::Graveyard,
            "your graveyard, the second zone of the cards you own",
        )?;
        zones.push(zone);
    }
    Ok(zones)
}

/// The introducer width of `there is|are` / `there's` and the offset of the
/// `on the battlefield` tail closing the counted object phrase, before the
/// end of the clause. Lexical lookahead only.
fn existential_battlefield_count_shape(cursor: &OracleTokenCursor<'_>) -> Option<(usize, usize)> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let introducer = super::existential_introducer_width(cursor)?;
    (introducer + 1..introducer + 16)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            word(*offset, "on") && word(offset + 1, "the") && word(offset + 2, "battlefield")
        })
        .map(|on| (introducer, on))
}

/// Lexical lookahead for `there is|are QUANTITY OBJECTS on the battlefield`.
pub(in crate::oracle::canonical) fn existential_battlefield_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    existential_battlefield_count_shape(cursor).is_some()
}

/// `there are thirteen or more creatures on the battlefield`, `there are no
/// creatures on the battlefield`, `there is a Mountain on the battlefield`,
/// `there are five or more other creatures on the battlefield`: the
/// existential form of a located count (CR 110.1). The counted phrase is the
/// shared object query over every player's permanents unless it names a
/// controller; the quantity is the shared threshold and `other` excludes the
/// source. The comparison is the same `Compare(count(QUERY), op, N)` as
/// `N OBJECTS are on the battlefield`, never a card count of a zone.
pub(in crate::oracle::canonical) fn recognize_existential_battlefield_count_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.existential-battlefield-count.introducer");
    let (introducer, on) = existential_battlefield_count_shape(cursor)
        .ok_or_else(|| cursor.fail("`there is|are` QUANTITY OBJECTS `on the battlefield`"))?;
    let location = cursor.position() + on;
    for _ in 0..introducer {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("condition.existential-battlefield-count.quantity");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.existential-battlefield-count.objects");
    let query = cursor.bounded(location, |cursor| {
        recognize_query_excluding_source(cursor, recognize_object_query)
    })?;
    cursor.enter("condition.existential-battlefield-count.domain");
    let atom = super::battlefield_permanent_count_atom(cursor, query, None, threshold)?;
    cursor.enter("condition.existential-battlefield-count.location");
    cursor.consume_phrase(&["on", "the", "battlefield"])?;
    Ok(atom)
}

/// Shared syntax is retained first; this consumer has not proved card P/T,
/// colors, nominal subtype identity or source-dependent characteristic reads.
fn card_count_predicate_supported(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::CardType(_)
        | ObjectPredicate::PermanentCard
        | ObjectPredicate::ObjectKind(ObjectKind::Card) => true,
        ObjectPredicate::Not(child) => card_count_predicate_supported(child),
        ObjectPredicate::Intersection(children) | ObjectPredicate::Union(children) => {
            !children.is_empty() && children.iter().all(card_count_predicate_supported)
        }
        // Printed characteristics of a card in a public or hidden zone are
        // its actual characteristics (CR 109.4 has no other source there).
        ObjectPredicate::Subtype(_)
        | ObjectPredicate::Color(_)
        | ObjectPredicate::Supertype(_)
        | ObjectPredicate::Relation(ObjectRelation::Named(_) | ObjectRelation::ChosenName) => true,
        // `with the same name as that spell` while a spell's cost is being
        // determined (CR 601.2f): each card's printed characteristic is
        // compared with the costed spell's.
        ObjectPredicate::Relation(ObjectRelation::Related(related))
            if matches!(related.kind, super::ObjectRelationKind::Shares(_))
                && related.anchor
                    == super::RelationAnchor::Described(super::DescribedObject::CostedSpell) =>
        {
            true
        }
        ObjectPredicate::Relation(
            ObjectRelation::DealtDamageToPlayerThisTurn { .. }
            | ObjectRelation::Targets(_)
            | ObjectRelation::Related(_)
            | ObjectRelation::CastFrom(_)
            | ObjectRelation::FromStartingDeck(_)
            | ObjectRelation::OwnedBy(_),
        ) => false,
        // A printed numeric characteristic of a card compared with a
        // literal (`with mana value 4 or greater`): the count's card filter
        // reads the candidate's printed value (CR 109.4, 202.3).
        ObjectPredicate::NumericComparison { right, .. } => {
            matches!(
                right.as_ref(),
                NumericExpression::Atom(NumericAtom::Integer(_))
            )
        }
        ObjectPredicate::IsCommander
        | ObjectPredicate::IsToken
        | ObjectPredicate::CharacteristicBatch(_)
        | ObjectPredicate::ColorQuantity(_)
        | ObjectPredicate::ExactManaCost(_)
        | ObjectPredicate::HasKeyword(_)
        | ObjectPredicate::Status(_)
        | ObjectPredicate::Designation(_)
        | ObjectPredicate::OwnedByAbilityController { .. }
        | ObjectPredicate::HasCounter(_)
        | ObjectPredicate::ChosenCreatureType
        | ObjectPredicate::ChosenColor
        | ObjectPredicate::Qualifier(_)
        | ObjectPredicate::ObjectKind(ObjectKind::Permanent | ObjectKind::Spell) => false,
    }
}

/// The object domains a lowered candidate query can name: permanents,
/// players, cards in a zone, spells. An unknown query names none.
pub(in crate::oracle::canonical) fn lowered_candidate_domains(
    candidates: &serde_json::Value,
) -> Vec<&'static str> {
    match candidates["kind"].as_str() {
        Some("permanents") => vec!["permanent"],
        Some("players") => vec!["player"],
        Some("anyTarget") => vec!["permanent", "player"],
        Some("cards") => vec!["card"],
        Some("spells" | "stackObjects") => vec!["spell"],
        Some("union") => candidates["sets"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(lowered_candidate_domains)
            .collect(),
        _ => Vec::new(),
    }
}

/// The type heads a lowered candidate query names positively, read with
/// the same hierarchy as `ObjectPredicate::positive_type_heads`: the
/// `where` filter's card types and subtypes through `and`/`or` only (a
/// negation names no head; a comparison operand, a counted collection or
/// any other relation names another object's heads, not the candidate's),
/// every set of a union, and the bare `permanent` noun for a permanent set
/// whose filter names no type (`target permanent`, `any target`).
pub(in crate::oracle::canonical) fn lowered_candidate_type_heads(
    candidates: &serde_json::Value,
) -> Vec<ObjectTypeHead> {
    fn filter_heads(filter: &serde_json::Value, heads: &mut Vec<ObjectTypeHead>) {
        match filter["kind"].as_str() {
            Some("cardTypeContains") => heads.extend(
                filter["value"]
                    .as_str()
                    .and_then(ObjectTypeHead::card_type_from_ir),
            ),
            Some("subtypeContains") => heads.extend(
                filter["value"]
                    .as_str()
                    .map(|name| ObjectTypeHead::Subtype(name.to_string())),
            ),
            Some("and" | "or") => filter["operands"]
                .as_array()
                .into_iter()
                .flatten()
                .for_each(|operand| filter_heads(operand, heads)),
            _ => {}
        }
    }
    match candidates["kind"].as_str() {
        Some("union") => candidates["sets"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(lowered_candidate_type_heads)
            .collect(),
        Some("permanents" | "anyTarget") => {
            let mut heads = Vec::new();
            filter_heads(&candidates["where"], &mut heads);
            if heads.is_empty() {
                // A permanent set without a type head is the bare
                // `permanent` noun; `any target` includes every permanent.
                heads.push(ObjectTypeHead::Permanent);
            }
            heads
        }
        _ => {
            let mut heads = Vec::new();
            filter_heads(&candidates["where"], &mut heads);
            heads
        }
    }
}

/// The type heads of a printed type line (`Legendary Creature — Dinosaur`):
/// its card types, its subtypes and, for a permanent card type, the
/// `permanent` noun. Supertypes name no head.
pub(in crate::oracle::canonical) fn type_line_type_heads(type_line: &str) -> Vec<ObjectTypeHead> {
    let mut parts = type_line.splitn(2, '\u{2014}');
    let types = parts.next().unwrap_or_default();
    let subtypes = parts.next().unwrap_or_default();
    let mut heads = types
        .split(|character: char| !character.is_alphanumeric())
        .filter_map(ObjectTypeHead::card_type_from_ir)
        .collect::<Vec<_>>();
    if heads.iter().any(
        |head| matches!(head, ObjectTypeHead::CardType(card_type) if card_type.is_permanent_type()),
    ) {
        heads.push(ObjectTypeHead::Permanent);
    }
    heads.extend(
        subtypes
            .split_whitespace()
            .filter(|word| !word.is_empty())
            .map(|word| ObjectTypeHead::Subtype(word.to_string())),
    );
    heads
}

#[cfg(test)]
#[path = "scoped_object_query_tests.rs"]
mod tests;
