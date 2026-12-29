//! `Enchant OBJECT` (CR 702.5a): the keyword restricts what an Aura spell can
//! target (CR 303.4a) and what the Aura can be attached to (CR 303.4d, 704.5m).
//! The restriction is the shared target-slot object query; this envelope only
//! owns the keyword word, the Aura source face and the optional terminator.
//! A card restriction may name its zone (`creature card in a graveyard`,
//! CR 303.4a, 115.1c); the zone is read by the shared card-origin reader.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CardTargetZoneOwner, CardZoneName, ObjectKind, ObjectPredicate, TargetSelector,
    declaration_predicate_is_closed, read_card_zone_origin, recognize_target_slot_selector,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EnchantKeywordNode {
    pub object: TargetSelector,
    /// `in a graveyard`: the restriction names cards in that zone instead of
    /// permanents (CR 303.4a, 303.4f).
    pub zone: Option<(CardTargetZoneOwner, CardZoneName)>,
    /// `put onto the battlefield with this Aura`: only the object linked to
    /// the Aura by the ability that put it onto the battlefield (CR 607.2a).
    pub linked_to_source: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EnchantState {
    Keyword,
    Object,
    ObjectDomain,
    Terminator,
    Reminder,
    Complete,
}

/// `face_is_aura` is the caller's proof that the printed face has the Aura
/// subtype; the keyword is meaningless on any other object.
pub(in crate::oracle::canonical) fn recognize_enchant_keyword(
    cursor: &mut OracleTokenCursor<'_>,
    face_is_aura: bool,
) -> MachineResult<EnchantKeywordNode> {
    let mut state = EnchantState::Keyword;
    let mut object = None;
    let mut object_span = (0, 0);
    let mut zone = None;
    let mut linked_to_source = false;
    loop {
        state = match state {
            EnchantState::Keyword => {
                cursor.enter("keyword.enchant.keyword");
                cursor.require(face_is_aura, "an Aura source face for the Enchant keyword")?;
                cursor.consume("enchant")?;
                EnchantState::Object
            }
            EnchantState::Object => {
                cursor.enter("keyword.enchant.object");
                let start = cursor.position();
                object = Some(recognize_target_slot_selector(cursor)?);
                object_span = (start, cursor.position());
                EnchantState::ObjectDomain
            }
            EnchantState::ObjectDomain => {
                cursor.enter("keyword.enchant.object-domain");
                let selector = cursor.require_value(object.as_ref(), "an enchantable object")?;
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("in"))
                {
                    // `creature card in a graveyard`: a card-domain query
                    // with no controller, then the shared card origin.
                    let card_query = match selector {
                        TargetSelector::Object(predicate)
                            if predicate.is_in_domain(ObjectKind::Card) =>
                        {
                            Some(predicate)
                        }
                        _ => None,
                    };
                    let predicate: &ObjectPredicate = cursor.require_value(
                        card_query,
                        "a card-domain restriction with no controller before its zone",
                    )?;
                    cursor.require(
                        declaration_predicate_is_closed(predicate),
                        "a card restriction closed at declaration",
                    )?;
                    cursor.consume("in")?;
                    zone = Some(read_card_zone_origin(cursor)?);
                    object_span.1 = cursor.position();
                    EnchantState::Terminator
                } else {
                    // The keyword's domain is the battlefield, so a bare
                    // subtype (`Forest`) is a permanent query; card-domain
                    // predicates are not.
                    // `player` / `opponent` (CR 303.4, 702.5d): the Aura
                    // targets and is attached to a player.
                    cursor.require(
                        matches!(selector, TargetSelector::Player(_))
                            || matches!(
                                selector,
                                TargetSelector::Object(predicate)
                                    | TargetSelector::ControlledObject { predicate, .. }
                                    if predicate.supports_domain(ObjectKind::Permanent)
                            ),
                        "a permanent object restriction, or a card restriction in a named zone",
                    )?;
                    if !matches!(selector, TargetSelector::Player(_))
                        && cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("put"))
                    {
                        // `creature put onto the battlefield with this Aura`:
                        // the object the source's linked ability moved
                        // (CR 607.2a), named by the Aura itself.
                        cursor.enter("keyword.enchant.linked-object");
                        cursor.consume_phrase(&[
                            "put",
                            "onto",
                            "the",
                            "battlefield",
                            "with",
                            "this",
                            "aura",
                        ])?;
                        linked_to_source = true;
                        object_span.1 = cursor.position();
                    }
                    EnchantState::Terminator
                }
            }
            EnchantState::Terminator => {
                cursor.enter("keyword.enchant.terminator");
                if cursor.peek() == Some(".") {
                    cursor.consume(".")?;
                }
                EnchantState::Reminder
            }
            EnchantState::Reminder => {
                cursor.enter("keyword.enchant.reminder");
                if cursor.peek() == Some("(") {
                    // The printed reminder restates the same restriction; it is
                    // validated token-for-token and never copied into IR.
                    let words = cursor
                        .token_slice(object_span.0, object_span.1)
                        .iter()
                        .map(|token| token.raw.clone())
                        .collect::<Vec<_>>();
                    cursor.consume("(")?;
                    cursor.consume("target")?;
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("an"))
                    {
                        cursor.consume("an")?;
                    } else {
                        cursor.consume("a")?;
                    }
                    for word in &words {
                        cursor.consume(word)?;
                    }
                    cursor.consume_phrase(&["as", "you", "cast", "this", "."])?;
                    cursor.consume_phrase(&["this", "card", "enters", "attached", "to", "that"])?;
                    let head = words
                        .first()
                        .ok_or_else(|| cursor.fail("the restricted object head"))?;
                    cursor.consume(head)?;
                    cursor.consume_phrase(&[".", ")"])?;
                }
                EnchantState::Complete
            }
            EnchantState::Complete => {
                cursor.enter("keyword.enchant.complete");
                cursor.finish()?;
                return Ok(EnchantKeywordNode {
                    object: cursor.require_value(object, "an enchantable object")?,
                    zone,
                    linked_to_source,
                });
            }
        };
    }
}
