use super::super::{MachineResult, OracleTokenCursor};
use super::{
    BoundObjectConditionNode, NumericComparisonOperator, ObjectPredicate, SelectorNumericProperty,
    TargetBinding, card_color_from_oracle_word, recognize_numeric_atom,
};
use super::{
    ConditionAtom, ConditionObjectReference, ConditionZone, ObjectStatus, ObjectZoneConditionNode,
    ReferencedObjectConditionNode, object_zones_at, recognize_source_reference,
    source_reference_starts_at,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// Recognizes `If it's a COLOR card,` while resolving `it` through an object
/// binding owned by the surrounding effect sequence.
pub(in crate::oracle::canonical) fn recognize_bound_object_color_condition(
    cursor: &mut OracleTokenCursor<'_>,
    object: TargetBinding,
) -> MachineResult<BoundObjectConditionNode> {
    cursor.enter("condition.bound-object-color.if");
    cursor.consume("if")?;
    cursor.enter("condition.bound-object-color.anaphor");
    let anaphor = cursor.consume_type("referenceWord")?;
    cursor.require(
        anaphor.raw.eq_ignore_ascii_case("it's") || anaphor.raw.eq_ignore_ascii_case("it’s"),
        "the bound-object anaphor `it's`",
    )?;
    cursor.enter("condition.bound-object-color.article");
    cursor.consume("a")?;
    cursor.enter("condition.bound-object-color.color");
    let color_token = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("a Magic color"))?;
    let color = card_color_from_oracle_word(&color_token.raw)
        .ok_or_else(|| cursor.fail("a Magic color"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("condition.bound-object-color.domain");
    cursor.consume("card")?;
    cursor.enter("condition.bound-object-color.separator");
    cursor.consume(",")?;
    cursor.enter("condition.bound-object-color.complete");
    Ok(BoundObjectConditionNode {
        object,
        predicate: ObjectPredicate::Color(color),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoundNumericConditionState {
    If,
    Anaphor,
    Relation,
    Property,
    Amount,
    ComparisonConnector,
    Direction,
    Complete,
}

/// Recognizes a numeric property condition over an object binding owned by a
/// parent effect, for example `if it has mana value 2 or less`.
///
/// The condition deliberately does not alter the target selector: legality is
/// checked when the spell resolves, which differs from `target creature with
/// mana value 2 or less` where the comparison constrains target declaration.
pub(in crate::oracle::canonical) fn recognize_bound_object_numeric_condition(
    cursor: &mut OracleTokenCursor<'_>,
    object: TargetBinding,
) -> MachineResult<BoundObjectConditionNode> {
    let mut state = BoundNumericConditionState::If;
    let mut amount = None;
    let mut operator = None;
    loop {
        state = match state {
            BoundNumericConditionState::If => {
                cursor.enter("condition.bound-object-numeric.if");
                cursor.consume("if")?;
                BoundNumericConditionState::Anaphor
            }
            BoundNumericConditionState::Anaphor => {
                cursor.enter("condition.bound-object-numeric.anaphor");
                // Any other verb phrase of the pronoun (`its power is less
                // than or equal to EXPR`, `it's white`, `it shares a color
                // with ...`) is the shared object predicate of the condition
                // language over the same bound target.
                if super::bound_pronoun_predicate_starts(cursor)
                    && !(cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
                        && cursor
                            .peek_ahead(1)
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("has"))
                        && cursor
                            .peek_ahead(2)
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("mana")))
                {
                    let predicate = super::recognize_bound_pronoun_predicate(cursor)?;
                    cursor.enter("condition.bound-object-numeric.complete");
                    return Ok(BoundObjectConditionNode { object, predicate });
                }
                let anaphor = cursor.consume_type("referenceWord")?;
                cursor.require(
                    anaphor.raw.eq_ignore_ascii_case("it"),
                    "the bound-object anaphor `it`",
                )?;
                BoundNumericConditionState::Relation
            }
            BoundNumericConditionState::Relation => {
                cursor.enter("condition.bound-object-numeric.relation");
                cursor.consume("has")?;
                BoundNumericConditionState::Property
            }
            BoundNumericConditionState::Property => {
                cursor.enter("condition.bound-object-numeric.property");
                cursor.consume_phrase(&["mana", "value"])?;
                BoundNumericConditionState::Amount
            }
            BoundNumericConditionState::Amount => {
                cursor.enter("condition.bound-object-numeric.amount");
                amount = Some(recognize_numeric_atom(cursor)?);
                BoundNumericConditionState::ComparisonConnector
            }
            BoundNumericConditionState::ComparisonConnector => {
                cursor.enter("condition.bound-object-numeric.comparison-connector");
                cursor.consume("or")?;
                BoundNumericConditionState::Direction
            }
            BoundNumericConditionState::Direction => {
                cursor.enter("condition.bound-object-numeric.direction");
                operator = Some(
                    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                        Some("less") => {
                            cursor.consume("less")?;
                            NumericComparisonOperator::LessThanOrEqual
                        }
                        Some("greater") => {
                            cursor.consume("greater")?;
                            NumericComparisonOperator::GreaterThanOrEqual
                        }
                        _ => return Err(cursor.fail("`less` or `greater`")),
                    },
                );
                BoundNumericConditionState::Complete
            }
            BoundNumericConditionState::Complete => {
                cursor.enter("condition.bound-object-numeric.complete");
                return Ok(BoundObjectConditionNode {
                    object,
                    predicate: ObjectPredicate::NumericComparison {
                        left: SelectorNumericProperty::ManaValue,
                        operator: cursor
                            .require_value(operator, "a numeric comparison operator")?,
                        right: Box::new(
                            cursor
                                .require_value(amount, "a numeric comparison amount")?
                                .into(),
                        ),
                    },
                });
            }
        };
    }
}

/// The zone of function (CR 113.6) an ability's own source declares with a
/// zone atom over itself: `if this card is in your graveyard`, `if NAME is
/// in the command zone or on the battlefield` (eminence, CR 903.3d is a
/// commander's own text). One typed value that the trigger guard, the
/// leading static gate and the activation restriction read from the same
/// `ObjectZone` atom of the shared condition grammar instead of matching
/// their own word lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SourceZoneOfFunction {
    Graveyard,
    Exile,
    Hand,
    /// The command zone or the battlefield: the zone pair a commander's
    /// eminence and command-zone triggers function from.
    CommandZoneOrBattlefield,
    /// The owner's graveyard or the battlefield (`if NAME is in your
    /// graveyard or on the battlefield`, CR 113.6): a triggered ability of
    /// the card functions from both zones; the guard stays its condition.
    GraveyardOrBattlefield,
}

impl SourceZoneOfFunction {
    /// The zone of function a source zone list may declare (a trigger guard
    /// keeps the atom as its intervening `if`, so a single command zone
    /// declares the pair the runtime observes and the guard narrows it).
    /// The graveyard paired with the battlefield, in either order, declares
    /// both. Any other list (the stack, a library, a hand or exile paired
    /// with another zone) declares none.
    pub(in crate::oracle::canonical) fn from_zones(zones: &[ConditionZone]) -> Option<Self> {
        match zones {
            [ConditionZone::Graveyard] => Some(Self::Graveyard),
            [ConditionZone::Exile] => Some(Self::Exile),
            [ConditionZone::Hand] => Some(Self::Hand),
            [ConditionZone::Command]
            | [ConditionZone::Command, ConditionZone::Battlefield]
            | [ConditionZone::Battlefield, ConditionZone::Command] => {
                Some(Self::CommandZoneOrBattlefield)
            }
            [ConditionZone::Graveyard, ConditionZone::Battlefield]
            | [ConditionZone::Battlefield, ConditionZone::Graveyard] => {
                Some(Self::GraveyardOrBattlefield)
            }
            _ => None,
        }
    }

    /// Whether `zones` names exactly this zone of function, so a parent
    /// that replaces the atom by the declaration (a static ability's
    /// `activeWhile`) loses no condition.
    pub(in crate::oracle::canonical) fn named_exactly_by(self, zones: &[ConditionZone]) -> bool {
        Self::from_zones(zones) == Some(self)
            && (self != Self::CommandZoneOrBattlefield || zones.len() == 2)
    }

    /// The zones of the atom a parent writes for this declaration.
    pub(in crate::oracle::canonical) fn zones(self) -> Vec<ConditionZone> {
        match self {
            Self::Graveyard => vec![ConditionZone::Graveyard],
            Self::Exile => vec![ConditionZone::Exile],
            Self::Hand => vec![ConditionZone::Hand],
            Self::CommandZoneOrBattlefield => {
                vec![ConditionZone::Command, ConditionZone::Battlefield]
            }
            Self::GraveyardOrBattlefield => {
                vec![ConditionZone::Graveyard, ConditionZone::Battlefield]
            }
        }
    }

    /// The source zone atom of this declaration, which the triggered
    /// parent lifts back into its zone of function (`of_atom`).
    pub(in crate::oracle::canonical) fn atom(self) -> ConditionAtom {
        ConditionAtom::ObjectZone(ObjectZoneConditionNode {
            object: ConditionObjectReference::SOURCE,
            zones: self.zones(),
            negated: false,
        })
    }

    /// The zone of function a non-negated zone atom over the ability's own
    /// source declares.
    pub(in crate::oracle::canonical) fn of_atom(atom: &ConditionAtom) -> Option<Self> {
        match atom {
            ConditionAtom::ObjectZone(ObjectZoneConditionNode {
                object,
                zones,
                negated: false,
            }) if *object == ConditionObjectReference::SOURCE => Self::from_zones(zones),
            ConditionAtom::ObjectSatisfies(ReferencedObjectConditionNode { object, predicate })
                if *object == ConditionObjectReference::SOURCE =>
            {
                Self::of_source_predicate(predicate)
            }
            _ => None,
        }
    }

    /// The zone of function a status of the source that only a card in one
    /// zone has declares: `suspended` (CR 702.62b) is a card in exile with
    /// suspend and a time counter, so `if this card is suspended` declares
    /// exile. A negated or composed predicate declares none.
    pub(in crate::oracle::canonical) fn of_source_predicate(
        predicate: &ObjectPredicate,
    ) -> Option<Self> {
        match predicate {
            ObjectPredicate::Status(ObjectStatus::Suspended) => Some(Self::Exile),
            _ => None,
        }
    }

    /// The `activeWhile` zone of a static ability functioning from this
    /// zone, for the zones whose static abilities the runtime reads: a
    /// graveyard (CR 604.3) and a commander's eminence pair. Exile and the
    /// hand declare no static zone here.
    pub(in crate::oracle::canonical) const fn static_zone(self) -> Option<&'static str> {
        match self {
            Self::Graveyard => Some("graveyard"),
            Self::CommandZoneOrBattlefield => Some("commandZoneOrBattlefield"),
            // No static collector reads a graveyard card and its permanent
            // as one zone pair yet.
            Self::Exile | Self::Hand | Self::GraveyardOrBattlefield => None,
        }
    }

    /// The `activationZone` of an activated ability restricted to this
    /// zone (`Activate only if this card is in your graveyard`, CR 602.5b):
    /// the graveyard, the off-battlefield activation zone the runtime
    /// offers with a condition-free cost list.
    pub(in crate::oracle::canonical) const fn activation_zone(self) -> Option<&'static str> {
        match self {
            Self::Graveyard => Some("graveyard"),
            Self::Exile
            | Self::Hand
            | Self::CommandZoneOrBattlefield
            | Self::GraveyardOrBattlefield => None,
        }
    }
}

/// `SOURCE is ZONE [or ZONE]` at the cursor: the source reference of the
/// lexical name resolver, the copula and the shared zone-list reader of the
/// condition grammar. Returns the declared zone of function and the
/// phrase's width when the list names it exactly; the cursor does not move.
/// The caller owns the boundary after the width (a static gate's `,` or
/// `and`, the end of an activation restriction's condition) and commits it.
pub(in crate::oracle::canonical) fn source_zone_of_function_declaration_at(
    cursor: &OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> Option<(SourceZoneOfFunction, usize)> {
    if !source_reference_starts_at(cursor.position(), cursor.peek(), name_links, name_failure) {
        return None;
    }
    let mut trial = cursor.clone();
    recognize_source_reference(&mut trial, name_links, name_failure).ok()?;
    let reference_width = trial.position() - cursor.position();
    let word = |offset: usize, expected: &str| {
        trial
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    // `is still in` restates a zone; it declares none.
    if !word(0, "is") || word(1, "still") {
        return None;
    }
    let (zones, zones_width) = object_zones_at(&trial, 1)?;
    let zone = SourceZoneOfFunction::from_zones(&zones)?;
    zone.named_exactly_by(&zones)
        .then_some((zone, reference_width + 1 + zones_width))
}

#[cfg(test)]
#[path = "bound_object_condition_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "bound_object_numeric_condition_tests.rs"]
mod numeric_tests;
