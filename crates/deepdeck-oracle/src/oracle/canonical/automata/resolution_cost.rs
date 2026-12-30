//! Optional resolution cost (CR 608.2c, 603.12):
//!
//! ```text
//! OptionalCost := CostSequence "." Outcome "," PROGRAM
//! ```
//!
//! The outcome connector (`if you do`, `if you don't`, `when you do`) is not
//! cost grammar: it resolves against the ActionResult antecedent of the one
//! binding environment (`binding_environment.rs`), whatever produced it.
//!
//! The cost is the shared `CostSequenceNode` of ordinary payment actions (see
//! `payment_action`). This parent projects each action onto the engine's
//! resolution `CostProgram` schema; an action without such a schema (several
//! chosen objects to sacrifice, discard or exile, a random discard, counters
//! of several unnamed kinds) fails explicitly at its own state. A list of
//! actions is one all-or-nothing `costSequence` (CR 118.3, 601.2h) whose parts
//! must not compete for battlefield resources. The outcome is program control
//! only: the body is an ordinary shared effect sequence chosen by the
//! enclosing program parent.
use crate::oracle::counter_name::CounterName;

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ChosenPaymentObjectsNode, CollectionSelectionMethod, CostListGrammar, CostQuantity,
    CostSequenceNode, CounterHolderNode, DesignatedPaymentObjects, KeywordActionPaymentNode,
    ManaCostNode, NumericAtom, NumericExpression, ObjectPredicate, ObjectQualifier,
    ObjectQueryNode, PaymentActionNode, PaymentLibraryEnd, PaymentObjectFilter, PaymentObjectsNode,
    PaymentOriginZone, PaymentSourceNoun, RemoveCountersPaymentNode, ResourcePaymentNode,
    TapObjectsCostNode, count_multiplier_starts, payment_action_starts, recognize_cost_sequence,
    recognize_count_multiplier, recognize_mana_cost,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ResolutionCostNode {
    Payment(ResourcePaymentNode),
    /// One permanent the payer controls; `another` excludes the source object.
    Sacrifice {
        object: ObjectQueryNode,
        exclude_source: bool,
    },
    /// `sacrifice this PERMANENT`: the resolving ability's source.
    SacrificeSource,
    /// `return a QUERY you control to its owner's hand`: one permanent the
    /// payer controls, chosen while paying (the activation `ReturnToHand`
    /// payment read at resolution, CR 118.3). `another` excludes the source.
    ReturnToHand {
        object: ObjectQueryNode,
        exclude_source: bool,
    },
    /// `exile another QUERY you control` in an `unless` payment: one
    /// permanent the payer controls, chosen while paying and exiled (CR
    /// 118.3, 406.3). The card it becomes is linked to the source when the
    /// card composes a reader of the exiled card (CR 607.2a, 702.72a).
    ExilePermanent {
        object: ObjectQueryNode,
        exclude_source: bool,
    },
    /// One card from the payer's hand matching the shared card selector.
    DiscardCard {
        filter: ObjectPredicate,
    },
    /// `discard their hand` in an `unless` payment: every card in the
    /// payer's hand, none when it is empty (CR 402.1, 701.9a).
    DiscardHand,
    /// `blight N` (keyword action): N -1/-1 counters on one creature the
    /// payer controls. Impossible without a creature, so it gates outcomes.
    Blight {
        amount: i64,
    },
    /// Tap N untapped permanents the payer controls (CR 118.3).
    TapObjects(TapObjectsCostNode),
    /// Counters removed from the resolving ability's source. An unnamed kind
    /// is one counter of any kind the payer chooses.
    RemoveSourceCounters {
        counter: Option<CounterName>,
        count: i64,
    },
    /// One card chosen from the payer's hand or graveyard and exiled.
    ExileCard {
        filter: ObjectPredicate,
        zone: PaymentOriginZone,
        exclude_source: bool,
    },
    /// A keyword action with a literal parameter paid while the ability
    /// resolves: `waterbend {N}` (CR 701.67a), `collect evidence N` (CR
    /// 701.59a), `forage` (CR 701.61a). The node is the activation cost's
    /// own: one payment schema serves activations and resolutions.
    KeywordAction(KeywordActionPaymentNode),
    /// `mill N cards` (CR 701.13a): unpayable with fewer than N library
    /// cards (CR 701.13b, 118.3).
    Mill {
        count: i64,
    },
    /// `exile the top [QUALITY] card of your graveyard` (CR 404.2): the
    /// latest card put into the payer's graveyard that matches.
    ExileGraveyardTop {
        filter: ObjectPredicate,
    },
    /// `put N [QUALITY] cards from your graveyard on top of|on the bottom of
    /// your library` (CR 401.4): N cards of the payer's choice, ordered by
    /// the payer.
    PutGraveyardCardsInLibrary {
        count: i64,
        filter: ObjectPredicate,
        position: PaymentLibraryEnd,
    },
    /// Several objects the payer chooses while paying, acted on together:
    /// `sacrifice two Mountains`, `discard two cards`, `return three basic
    /// lands you control to their owner's hand`, `sacrifice any number of
    /// creatures with total power 12 or greater` (CR 118.3, 701.17a).
    ChosenObjects(ResolutionObjectSetNode),
    /// `A and B`: every part is paid, or none (CR 118.3).
    Sequence(Vec<ResolutionCostNode>),
    /// `{1} for each QUERY` (`per` paid `count` times, CR 107.3) or `{2}
    /// plus an additional {1} for each QUERY` (`base` once, then `per` for
    /// each counted object): one mana payment whose amount the count scales.
    /// Each written cost is fixed; a scaled cost with a base is generic.
    ScaledMana {
        base: Option<ManaCostNode>,
        per: ManaCostNode,
        count: NumericExpression,
    },
}

/// A set of objects one resolution cost action is performed on: how many
/// the payer chooses, among which candidates, and the constraints the whole
/// chosen set must satisfy. A count chosen while paying (`any number of`,
/// `one or more`, `up to N`) is the payer's (CR 601.2h via 118.3); an exact
/// count is that many objects, or the cost is unpayable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ResolutionObjectSetNode {
    pub action: ResolutionSetAction,
    pub minimum: i64,
    /// `None`: every payable candidate may be chosen.
    pub maximum: Option<i64>,
    pub candidates: ResolutionSetCandidates,
    /// Constraints over the chosen set (`with total power 12 or greater`,
    /// `with different names`), split off the candidate query.
    pub constraints: Vec<ObjectQualifier>,
    /// `other`: the resolving ability's source is not a candidate.
    pub exclude_source: bool,
}

/// The action a resolution object-set cost performs on each chosen object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ResolutionSetAction {
    Sacrifice,
    ReturnToHand,
    Tap,
    Discard,
    Exile,
}

impl ResolutionSetAction {
    /// The engine's action word of the `payChosenObjects` cost.
    pub(in crate::oracle::canonical) const fn engine_action(self) -> &'static str {
        match self {
            Self::Sacrifice => "sacrifice",
            Self::ReturnToHand => "returnToOwnersHand",
            Self::Tap => "tap",
            Self::Discard => "discard",
            Self::Exile => "exile",
        }
    }
}

/// The candidates of a resolution object-set cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ResolutionSetCandidates {
    /// Permanents the payer controls matching the candidate predicate.
    Permanents(ObjectPredicate),
    /// Cards in one of the payer's zones matching the card predicate.
    Cards {
        filter: ObjectPredicate,
        zone: PaymentOriginZone,
    },
}

/// The largest number of objects a resolution object-set cost enumerates
/// as one bounded payment (the casting declaration's own bound).
const MAX_RESOLUTION_SET_OBJECTS: i64 = 64;

/// The resource a resolution cost part consumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CostResource {
    Hand,
    Graveyard,
    /// The payer's life (CR 119.4): paid before any mana or battlefield
    /// part, so its payability is checked against the life total the payer
    /// has while the cost is paid (`pay {1} and 1 life`).
    Life,
    /// Mana and battlefield objects: mana abilities may consume any.
    Battlefield,
    /// The payer's own counters (`{E}`): no other part consumes them.
    PlayerCounters,
    /// The payer's library (`mill N cards`).
    Library,
}

impl ResolutionCostNode {
    /// Whether some part exiles a permanent the payer controls.
    pub(in crate::oracle::canonical) fn exiles_permanent(&self) -> bool {
        match self {
            Self::ExilePermanent { .. } => true,
            Self::Sequence(parts) => parts.iter().any(Self::exiles_permanent),
            _ => false,
        }
    }

    /// True when paying discards the payer's whole hand.
    fn discards_hand(&self) -> bool {
        match self {
            Self::DiscardHand => true,
            Self::Sequence(parts) => parts.iter().any(Self::discards_hand),
            _ => false,
        }
    }

    /// Two parts of one list must not compete for one resource (a land
    /// tapped for mana or sacrificed, one card exiled twice): then each
    /// part's own payability is the whole list's payability (CR 118.3).
    fn resource(&self) -> CostResource {
        match self {
            Self::DiscardCard { .. }
            | Self::DiscardHand
            | Self::ExileCard {
                zone: PaymentOriginZone::Hand,
                ..
            } => CostResource::Hand,
            Self::ExileCard {
                zone: PaymentOriginZone::Graveyard,
                ..
            } => CostResource::Graveyard,
            Self::Payment(ResourcePaymentNode::PlayerCounters(_)) => CostResource::PlayerCounters,
            Self::Payment(ResourcePaymentNode::Life(_)) => CostResource::Life,
            Self::KeywordAction(KeywordActionPaymentNode::CollectEvidence { .. })
            | Self::ExileGraveyardTop { .. }
            | Self::PutGraveyardCardsInLibrary { .. } => CostResource::Graveyard,
            Self::Mill { .. } => CostResource::Library,
            Self::ChosenObjects(ResolutionObjectSetNode {
                candidates: ResolutionSetCandidates::Cards { zone, .. },
                ..
            }) => match zone {
                PaymentOriginZone::Hand => CostResource::Hand,
                PaymentOriginZone::Graveyard => CostResource::Graveyard,
            },
            _ => CostResource::Battlefield,
        }
    }
}

pub(in crate::oracle::canonical) fn optional_cost_head(cursor: &OracleTokenCursor<'_>) -> bool {
    !cursor
        .peek_token()
        .is_some_and(|token| token.token_type == "manaSymbol" || token.token_type == "tapSymbol")
        && payment_action_starts(cursor)
}

/// One resolution cost: the shared cost sequence projected onto the engine's
/// single resolution `CostProgram`.
pub(in crate::oracle::canonical) fn recognize_resolution_cost(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ResolutionCostNode> {
    cursor.enter("cost.resolution.verb");
    let sequence = recognize_cost_sequence(
        cursor,
        CostListGrammar {
            comma: true,
            and: true,
        },
    )?;
    let cost = project_resolution_cost_sequence(cursor, sequence)?;
    // `you may exile a creature you control. If you do, ...` is the shared
    // optional exile effect (CR 608.2c), not a cost: only an `unless`
    // payment reads a permanent exile as a cost program.
    cursor.enter("cost.resolution.exile-permanent.optional");
    cursor.require(
        !cost.exiles_permanent(),
        "an exiled permanent read by the optional exile effect (a permanent exile cost is an `unless` payment)",
    )?;
    // `you may discard your hand. If you do, ...` is the shared optional
    // discard effect, for the same reason.
    if cost.discards_hand() {
        cursor.enter("cost.resolution.unsupported-action");
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
            "a hand discarded by the optional discard effect (discarding a hand is an `unless` payment)",
        ));
    }
    Ok(cost)
}

/// The scaled amount after one mana payment, when it follows (`{1} for each
/// card in your graveyard`, `{2} plus an additional {1} for each Faerie you
/// control`, CR 107.3): the payment becomes one `ScaledMana` cost. Any other
/// cost, or a mana payment without a following scale, is returned as read.
/// A written variable amount cannot be scaled: it fails here.
pub(in crate::oracle::canonical) fn extend_scaled_mana_payment(
    cursor: &mut OracleTokenCursor<'_>,
    cost: ResolutionCostNode,
) -> MachineResult<ResolutionCostNode> {
    let ResolutionCostNode::Payment(ResourcePaymentNode::Mana(written)) = &cost else {
        return Ok(cost);
    };
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let additional =
        word(cursor, 0, "plus") && word(cursor, 1, "an") && word(cursor, 2, "additional");
    if !additional && !count_multiplier_starts(cursor) {
        return Ok(cost);
    }
    let written = written.clone();
    let (base, per) = if additional {
        cursor.enter("cost.resolution.scaled-mana.additional");
        cursor.consume_phrase(&["plus", "an", "additional"])?;
        (Some(written), recognize_mana_cost(cursor)?)
    } else {
        (None, written)
    };
    cursor.enter("cost.resolution.scaled-mana.count");
    cursor.require(
        count_multiplier_starts(cursor),
        "`for each COUNTABLE` after the additional mana",
    )?;
    let count = recognize_count_multiplier(cursor)?;
    cursor.enter("cost.resolution.scaled-mana.symbols");
    cursor.require(
        !per.contains_variable_x() && base.as_ref().is_none_or(|base| !base.contains_variable_x()),
        "fixed mana symbols in a scaled payment (a written X is not scaled)",
    )?;
    cursor.require(
        base.is_none()
            || (per.generic_payment_expression().is_some()
                && base
                    .as_ref()
                    .is_some_and(|base| base.generic_payment_expression().is_some())),
        "generic mana in a base payment and its additional amount",
    )?;
    Ok(ResolutionCostNode::ScaledMana { base, per, count })
}

/// Projects a recognized cost sequence onto one resolution `CostProgram`,
/// whichever parent read it (an optional cost, an `unless` payment).
pub(in crate::oracle::canonical) fn project_resolution_cost_sequence(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: CostSequenceNode<PaymentActionNode>,
) -> MachineResult<ResolutionCostNode> {
    cursor.enter("cost.resolution.sequence");
    let mut parts = sequence
        .costs
        .into_iter()
        .map(|payment| resolution_cost_from_payment(cursor, payment))
        .collect::<MachineResult<Vec<_>>>()?;
    if parts.len() == 1 {
        return Ok(parts.remove(0));
    }
    cursor.enter("cost.resolution.sequence.forage");
    // Forage pays with graveyard cards or a Food, as the payer chooses: it
    // competes with every other part, so it is paid alone.
    cursor.require(
        !parts.iter().any(|part| {
            matches!(
                part,
                ResolutionCostNode::KeywordAction(KeywordActionPaymentNode::Forage)
            )
        }),
        "forage as the whole resolution cost (it shares the graveyard and the battlefield)",
    )?;
    cursor.enter("cost.resolution.sequence.resources");
    let mut resources = parts
        .iter()
        .map(ResolutionCostNode::resource)
        .collect::<Vec<_>>();
    resources.sort();
    cursor.require(
        resources.windows(2).all(|pair| pair[0] != pair[1]),
        "resolution cost parts drawing on distinct resources (one mana or battlefield payment, one life payment; one card per zone)",
    )?;
    Ok(ResolutionCostNode::Sequence(parts))
}

/// Projects one payment action onto the resolution `CostProgram` schema
/// (`crates/deepdeck-engine-runtime/src/engine/resolution_costs`). The payer is the enclosing program's.
pub(in crate::oracle::canonical) fn resolution_cost_from_payment(
    cursor: &mut OracleTokenCursor<'_>,
    payment: PaymentActionNode,
) -> MachineResult<ResolutionCostNode> {
    match payment {
        // Actions the resolution cost program has no schema for fail here,
        // never approximated by another program.
        PaymentActionNode::Untap(_)
        | PaymentActionNode::ReturnToHand(PaymentObjectsNode::Source(_))
        | PaymentActionNode::ReturnToHand(PaymentObjectsNode::Designated(_))
        | PaymentActionNode::Sacrifice(PaymentObjectsNode::Designated(_))
        | PaymentActionNode::Discard(PaymentObjectsNode::Designated(
            DesignatedPaymentObjects::LibraryTop { .. }
            | DesignatedPaymentObjects::GraveyardTop { .. }
            | DesignatedPaymentObjects::Attached(_),
        ))
        | PaymentActionNode::Tap(PaymentObjectsNode::Designated(_))
        | PaymentActionNode::Exile {
            objects:
                PaymentObjectsNode::Designated(
                    DesignatedPaymentObjects::Hand
                    | DesignatedPaymentObjects::LibraryTop { .. }
                    | DesignatedPaymentObjects::Attached(_),
                ),
            ..
        }
        | PaymentActionNode::PutCounters(_)
        | PaymentActionNode::Reveal { .. }
        | PaymentActionNode::PutInLibrary {
            objects: PaymentObjectsNode::Source(_) | PaymentObjectsNode::Designated(_),
            ..
        }
        | PaymentActionNode::Exert(_) => {
            cursor.enter("cost.resolution.unsupported-action");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
                "a resolution cost the engine can pay (pay, sacrifice, discard, tap, exile, remove counters, blight)",
            ))
        }
        PaymentActionNode::Pay(payment) => {
            cursor.require(
                !matches!(&payment, ResourcePaymentNode::Life(life) if life.fixed_amount().is_none()),
                "a fixed life payment (an evaluated life amount has no resolution-cost route)",
            )?;
            // Only an activation announces an X (CR 107.3a).
            cursor.require(
                !matches!(
                    &payment,
                    ResourcePaymentNode::PlayerCounters(counters)
                        if counters.count == NumericAtom::VariableX
                ),
                "a fixed number of player counters",
            )?;
            Ok(ResolutionCostNode::Payment(payment))
        }
        PaymentActionNode::ReturnToHand(PaymentObjectsNode::Chosen(chosen)) => {
            cursor.enter("cost.resolution.return.quantity");
            if !single_chosen_object(&chosen) {
                return resolution_object_set(
                    cursor,
                    ResolutionSetAction::ReturnToHand,
                    chosen,
                    None,
                )
                .map(ResolutionCostNode::ChosenObjects);
            }
            cursor.enter("cost.resolution.return.selection-method");
            cursor.require(
                chosen.method == CollectionSelectionMethod::Choice,
                "a payer-chosen returned permanent",
            )?;
            let PaymentObjectFilter::Permanents(object) = chosen.filter else {
                return Err(cursor.fail("a permanent the payer controls"));
            };
            Ok(ResolutionCostNode::ReturnToHand {
                object,
                exclude_source: chosen.exclude_source,
            })
        }
        // `tap any number of untapped creatures you control with total power
        // N or greater` (CR 118.3): the chosen tapped set with the same
        // lower bound a set constraint states.
        PaymentActionNode::TapTotalPower(node) => {
            cursor.enter("cost.resolution.total-power-tap");
            cursor.require(
                payer_controls(&node.object),
                "permanents the payer controls (another controller cannot pay this cost)",
            )?;
            Ok(ResolutionCostNode::ChosenObjects(ResolutionObjectSetNode {
                action: ResolutionSetAction::Tap,
                minimum: 0,
                maximum: None,
                candidates: ResolutionSetCandidates::Permanents(node.object.predicate),
                constraints: vec![ObjectQualifier::TotalAtLeast {
                    property: super::SelectorNumericProperty::Power,
                    minimum: Box::new(NumericExpression::from(node.minimum_power)),
                }],
                exclude_source: node.exclude_source,
            }))
        }
        PaymentActionNode::Blight { amount } => Ok(ResolutionCostNode::Blight { amount }),
        PaymentActionNode::Mill { count } => {
            cursor.enter("cost.resolution.mill.quantity");
            cursor.require(count > 0, "a positive number of milled cards")?;
            Ok(ResolutionCostNode::Mill { count })
        }
        PaymentActionNode::Exile {
            objects:
                PaymentObjectsNode::Designated(DesignatedPaymentObjects::GraveyardTop { filter }),
            ..
        } => Ok(ResolutionCostNode::ExileGraveyardTop { filter }),
        PaymentActionNode::PutInLibrary {
            objects: PaymentObjectsNode::Chosen(chosen),
            origin,
            position,
        } => {
            cursor.enter("cost.resolution.put-cards.origin");
            cursor.require(
                origin == Some(PaymentOriginZone::Graveyard),
                "cards put into a library `from your graveyard`",
            )?;
            cursor.enter("cost.resolution.put-cards.selection");
            cursor.require(
                !chosen.exclude_source && chosen.method == CollectionSelectionMethod::Choice,
                "graveyard cards of the payer's choice, without `another`",
            )?;
            cursor.enter("cost.resolution.put-cards.quantity");
            let count = chosen
                .count
                .literal()
                .filter(|count| (1..=4).contains(count))
                .ok_or_else(|| cursor.fail("a literal number of cards from one to four"))?;
            let PaymentObjectFilter::Cards(filter) = chosen.filter else {
                return Err(cursor.fail("a card operand"));
            };
            Ok(ResolutionCostNode::PutGraveyardCardsInLibrary {
                count,
                filter,
                position,
            })
        }
        PaymentActionNode::Sacrifice(PaymentObjectsNode::Source(noun)) => {
            cursor.enter("cost.resolution.sacrifice.source");
            cursor.require(
                noun == PaymentSourceNoun::Permanent,
                "a permanent source noun",
            )?;
            Ok(ResolutionCostNode::SacrificeSource)
        }
        PaymentActionNode::Sacrifice(PaymentObjectsNode::Chosen(chosen)) => {
            cursor.enter("cost.resolution.sacrifice.quantity");
            if !single_chosen_object(&chosen) {
                return resolution_object_set(cursor, ResolutionSetAction::Sacrifice, chosen, None)
                    .map(ResolutionCostNode::ChosenObjects);
            }
            let PaymentObjectFilter::Permanents(object) = chosen.filter else {
                return Err(cursor.fail("a permanent operand"));
            };
            Ok(ResolutionCostNode::Sacrifice {
                object,
                exclude_source: chosen.exclude_source,
            })
        }
        PaymentActionNode::Discard(PaymentObjectsNode::Chosen(chosen)) => {
            cursor.enter("cost.resolution.discard.source-exclusion");
            cursor.require(!chosen.exclude_source, "a discarded card without `another`")?;
            cursor.enter("cost.resolution.discard.quantity");
            if !single_chosen_object(&chosen) {
                return resolution_object_set(
                    cursor,
                    ResolutionSetAction::Discard,
                    chosen,
                    Some(PaymentOriginZone::Hand),
                )
                .map(ResolutionCostNode::ChosenObjects);
            }
            cursor.enter("cost.resolution.discard.selection-method");
            cursor.require(
                chosen.method == CollectionSelectionMethod::Choice,
                "a payer-chosen discarded card (random cost discard is unsupported)",
            )?;
            let PaymentObjectFilter::Cards(filter) = chosen.filter else {
                return Err(cursor.fail("a card operand"));
            };
            Ok(ResolutionCostNode::DiscardCard { filter })
        }
        PaymentActionNode::Discard(PaymentObjectsNode::Designated(
            DesignatedPaymentObjects::Hand,
        )) => Ok(ResolutionCostNode::DiscardHand),
        PaymentActionNode::Discard(PaymentObjectsNode::Source(_)) => {
            cursor.enter("cost.resolution.discard.source");
            Err(cursor.fail("a discarded card from hand chosen while paying"))
        }
        PaymentActionNode::Tap(PaymentObjectsNode::Chosen(chosen)) => {
            cursor.enter("cost.resolution.tap.quantity");
            // A literal number of untapped permanents keeps its tap program;
            // a number chosen while paying or a constraint over the tapped
            // set is one object-set payment.
            let set_constrained = matches!(
                &chosen.filter,
                PaymentObjectFilter::Permanents(object) if object.predicate.contains_set_constraint()
            );
            if chosen.count.literal().is_none() || set_constrained {
                return resolution_object_set(cursor, ResolutionSetAction::Tap, chosen, None)
                    .map(ResolutionCostNode::ChosenObjects);
            }
            let PaymentObjectFilter::Permanents(object) = chosen.filter else {
                return Err(cursor.fail("a permanent operand"));
            };
            let count = chosen
                .count
                .literal()
                .ok_or_else(|| cursor.fail("a literal number of tapped permanents"))?;
            Ok(ResolutionCostNode::TapObjects(TapObjectsCostNode {
                count,
                object,
                exclude_source: chosen.exclude_source,
            }))
        }
        PaymentActionNode::Tap(PaymentObjectsNode::Source(_)) => {
            cursor.enter("cost.resolution.tap.source");
            Err(cursor.fail("untapped permanents chosen while paying"))
        }
        PaymentActionNode::Exile {
            objects: PaymentObjectsNode::Chosen(chosen),
            origin: None,
        } if matches!(chosen.filter, PaymentObjectFilter::Permanents(_)) => {
            cursor.enter("cost.resolution.exile-permanent.quantity");
            cursor.require(
                chosen.count == NumericAtom::Integer(1),
                "one exiled permanent (several exiled permanents have no resolution cost program)",
            )?;
            let PaymentObjectFilter::Permanents(object) = chosen.filter else {
                return Err(cursor.fail("a permanent the payer controls"));
            };
            Ok(ResolutionCostNode::ExilePermanent {
                object,
                exclude_source: chosen.exclude_source,
            })
        }
        PaymentActionNode::Exile {
            objects: PaymentObjectsNode::Chosen(chosen),
            origin,
        } => {
            cursor.enter("cost.resolution.exile.origin");
            let zone = cursor.require_value(origin, "`from your hand` or `from your graveyard`")?;
            cursor.enter("cost.resolution.exile.quantity");
            if !single_chosen_object(&chosen) {
                return resolution_object_set(
                    cursor,
                    ResolutionSetAction::Exile,
                    chosen,
                    Some(zone),
                )
                .map(ResolutionCostNode::ChosenObjects);
            }
            cursor.enter("cost.resolution.exile.selection-method");
            cursor.require(
                chosen.method == CollectionSelectionMethod::Choice,
                "a payer-chosen exiled card (random cost exile is unsupported)",
            )?;
            let PaymentObjectFilter::Cards(filter) = chosen.filter else {
                return Err(cursor.fail("a card operand"));
            };
            Ok(ResolutionCostNode::ExileCard {
                filter,
                zone,
                exclude_source: chosen.exclude_source,
            })
        }
        PaymentActionNode::Exile {
            objects: PaymentObjectsNode::Source(_),
            ..
        } => {
            cursor.enter("cost.resolution.exile.source");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
                "a resolution cost the engine can pay (exiling the source has no resolution cost program)",
            ))
        }
        PaymentActionNode::RemoveCounters(RemoveCountersPaymentNode {
            count,
            counter,
            holder,
        }) => {
            cursor.enter("cost.resolution.remove-counters.holder");
            cursor.require(
                holder == CounterHolderNode::Source(PaymentSourceNoun::Permanent),
                "counters removed from the source permanent (`from this PERMANENT`)",
            )?;
            cursor.enter("cost.resolution.remove-counters.quantity");
            let count = count
                .literal()
                .ok_or_else(|| cursor.fail("a literal number of removed counters"))?;
            cursor.enter("cost.resolution.remove-counters.unnamed-quantity");
            cursor.require(
                counter.is_some() || count == 1,
                "a named counter kind when removing more than one counter",
            )?;
            Ok(ResolutionCostNode::RemoveSourceCounters { counter, count })
        }
        // CR 701: a keyword action read as a cost, paid by the activation
        // cost's own schema. A written X has no producer while the ability
        // resolves, and behold has no resolution payment: both stop here.
        PaymentActionNode::KeywordAction(action) => {
            cursor.enter("cost.resolution.keyword-action");
            match &action {
                KeywordActionPaymentNode::Waterbend {
                    amount: NumericAtom::Integer(_),
                    ..
                }
                | KeywordActionPaymentNode::CollectEvidence {
                    amount: NumericAtom::Integer(_),
                }
                | KeywordActionPaymentNode::Forage => Ok(ResolutionCostNode::KeywordAction(action)),
                _ => Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
                    match action.canonical_id() {
                        "waterbend" => {
                            "a resolution cost program for waterbend {X} (CR 701.67a; X has no producer at resolution)"
                        }
                        "collect-evidence" => {
                            "a resolution cost program for collect evidence X (CR 701.59a; X has no producer at resolution)"
                        }
                        _ => "a resolution cost program for this keyword action",
                    },
                )),
            }
        }
    }
}

/// One object chosen while paying, without a constraint over a chosen set:
/// the single-object resolution nodes represent it.
fn single_chosen_object(chosen: &ChosenPaymentObjectsNode) -> bool {
    let predicate = match &chosen.filter {
        PaymentObjectFilter::Permanents(object) => &object.predicate,
        PaymentObjectFilter::Cards(filter) => filter,
    };
    matches!(chosen.count, CostQuantity::Exactly(NumericAtom::Integer(1)))
        && !predicate.contains_set_constraint()
}

/// Whether a chosen permanent operand names only the payer's permanents:
/// no controller phrase, or `you control` (CR 701.21a, 701.26a: only the
/// controller sacrifices or taps a permanent for a cost).
fn payer_controls(object: &super::ObjectQueryNode) -> bool {
    matches!(
        object.controller,
        None | Some(super::ObjectControllerScope::AbilityController)
    )
}

/// Projects a chosen operand the single-object nodes do not represent (a
/// count above one, a number the payer chooses while paying, a constraint
/// over the chosen set) onto one resolution object-set cost. The constraints
/// are the members of the operand's top-level conjunction (`creatures with
/// total power 12 or greater`); the rest is the candidate predicate. An
/// announced X, the universal `all`, a random selection or a bound that
/// reads X has no producer while the ability resolves and fails here.
fn resolution_object_set(
    cursor: &mut OracleTokenCursor<'_>,
    action: ResolutionSetAction,
    chosen: ChosenPaymentObjectsNode,
    zone: Option<PaymentOriginZone>,
) -> MachineResult<ResolutionObjectSetNode> {
    cursor.enter("cost.resolution.object-set.quantity");
    let (minimum, maximum) = match chosen.count {
        CostQuantity::Exactly(NumericAtom::Integer(count)) => (count, Some(count)),
        CostQuantity::Exactly(NumericAtom::VariableX) => {
            return Err(cursor.fail(
                "a literal number or a number chosen while paying (X has no producer while the ability resolves)",
            ));
        }
        CostQuantity::Chosen(bounds) if bounds.exhaustive => {
            return Err(cursor.fail(
                "a number of objects chosen while paying (`all` has no resolution cost program)",
            ));
        }
        CostQuantity::Chosen(bounds) => (bounds.minimum, bounds.maximum),
    };
    cursor.require(
        (0..=MAX_RESOLUTION_SET_OBJECTS).contains(&minimum)
            && maximum.is_none_or(|maximum| {
                maximum >= minimum.max(1) && maximum <= MAX_RESOLUTION_SET_OBJECTS
            }),
        "a bounded number of chosen objects (at most 64)",
    )?;
    cursor.enter("cost.resolution.object-set.selection-method");
    cursor.require(
        chosen.method == CollectionSelectionMethod::Choice,
        "objects the payer chooses (a random cost selection is unsupported)",
    )?;
    cursor.enter("cost.resolution.object-set.constraints");
    let (predicate, is_permanent) = match &chosen.filter {
        PaymentObjectFilter::Permanents(object) => {
            cursor.require(
                payer_controls(object),
                "permanents the payer controls (another controller cannot pay this cost)",
            )?;
            (&object.predicate, true)
        }
        PaymentObjectFilter::Cards(filter) => (filter, false),
    };
    let (predicate, constraints) = cursor.require_value(
        predicate.split_set_constraints(),
        "constraints over the chosen set in the top-level conjunction of a nominal operand",
    )?;
    cursor.require(
        constraints.iter().all(|constraint| !constraint.uses_x()),
        "a literal bound over the chosen set (X has no producer while the ability resolves)",
    )?;
    cursor.enter("cost.resolution.object-set.candidates");
    let candidates = match (is_permanent, zone) {
        (true, None) => ResolutionSetCandidates::Permanents(predicate),
        (false, Some(zone)) => ResolutionSetCandidates::Cards {
            filter: predicate,
            zone,
        },
        _ => return Err(cursor.fail("permanents the payer controls, or cards in the payer's zone")),
    };
    Ok(ResolutionObjectSetNode {
        action,
        minimum,
        maximum,
        candidates,
        constraints,
        exclude_source: chosen.exclude_source,
    })
}

#[cfg(test)]
#[path = "resolution_cost_tests.rs"]
mod tests;
