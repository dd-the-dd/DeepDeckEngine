//! Additional costs of a spell (CR 601.2b, 601.2f-h, 118.8).
//!
//! ```text
//! AdditionalCost := Header ["you" "may"] Alternatives [Repetition] "."
//!                   [Reminder] [PaymentReduction]
//! Header         := "as an additional cost to cast this spell ,"
//! Repetition     := "any" "number" "of" "times"   (optional mana branch only)
//! Alternatives   := Branch
//!                 | Branch "or" Branch ("or" Branch)*
//!                 | Branch ("," Branch)+ "," "or" Branch
//! Branch         := PaymentAction ("and" PaymentAction)*
//! PaymentReduction := CastingReduction   (shared `casting_reduction.rs`,
//!                     subject `this spell`, unconditional)
//! ```
//!
//! A fixed-set action names every payable object (`sacrifice all creatures
//! you control`, `discard your hand`, `exile all cards from your
//! graveyard`, CR 601.2h): the set is evaluated when the cost is paid, with
//! no announced number (CR 601.2b), and the runtime records it for the
//! spell's effects (`the total power of the sacrificed creatures`).
//! A chosen-objects action names a literal count, the spell's announced X
//! (`exile X cards from your graveyard`, CR 107.3a) or a number the caster
//! announces while casting (`you may exile any number of black cards from
//! your hand`, CR 601.2b); `at random` (`discard a card at random`, CR
//! 701.9b) selects the cards while the cost is paid. The payment reduction
//! is the spell's static ability functioning while it is cast (CR 601.2f),
//! read by the shared casting-reduction reader. The frame publishes its one
//! payer-chosen number as the cost-chosen slot of the binding environment
//! (`quantity_slot.rs`), so `for each card exiled this way` restates it
//! through the shared count grammar; an announced X is not that slot.
//!
//! The header is the shared `recognize_mandatory_additional_cost_header`;
//! each payment action is the shared cost reader (`payment_action.rs`), so the
//! additional cost reuses every action, object query and card selector of
//! activation and resolution costs. This frame only owns the alternatives
//! (CR 601.2b: the caster announces which one they pay), the optional
//! envelope (`you may`, a choice whose payment the spell may later read) and
//! the projection of each action onto the casting cost schema. A branch or an
//! action the casting schema cannot represent fails explicitly at its own
//! state; an unsupported alternative never degrades to the other one.
use crate::oracle::counter_name::CounterName;
use crate::oracle::syntax::recognize_oracle_entities;

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CollectionSelectionMethod, CounterHolderNode, ManaCostNode, NumericAtom, ObjectControllerScope,
    ObjectKind, ObjectPredicate, ObjectQueryNode, PaymentActionNode, PaymentObjectFilter,
    PaymentObjectsNode, PaymentOriginZone, ResourcePaymentNode, number_word,
    object_predicate_uses_x, recognize_mandatory_additional_cost_header, recognize_numeric_atom,
    recognize_payment_action,
};

/// One action of an additional cost, projected onto the casting cost schema.
/// Every chosen object is chosen while casting (CR 601.2h), never targeted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AdditionalCostActionNode {
    /// `pay {2}{B}`.
    PayMana(ManaCostNode),
    /// `pay N life`.
    /// A fixed amount of life (CR 119.4).
    PayLife(i64),
    /// `pay X life` (CR 601.2b, 107.3a): life equal to the X the caster
    /// announces while casting.
    PayAnnouncedXLife,
    /// `sacrifice N QUERY` (permanents the caster controls, CR 701.17a).
    Sacrifice { count: i64, object: ObjectQueryNode },
    /// `discard N CARDS` (cards in the caster's hand).
    Discard { count: i64, filter: ObjectPredicate },
    /// `exile N CARDS from your hand|graveyard`.
    ExileCards {
        count: i64,
        filter: ObjectPredicate,
        zone: PaymentOriginZone,
    },
    /// `tap N untapped QUERY you control`.
    Tap { count: i64, object: ObjectQueryNode },
    /// `return N QUERY you control to its owner's hand`.
    ReturnToHand { count: i64, object: ObjectQueryNode },
    /// `reveal N CARDS from your hand`.
    Reveal { count: i64, filter: ObjectPredicate },
    /// `put N KIND counters on a QUERY you control`.
    PutCounters {
        counter: CounterName,
        count: i64,
        object: ObjectQueryNode,
    },
    /// `blight N` (CR 701.65a): N -1/-1 counters on a creature the caster
    /// controls.
    Blight { amount: i64 },
    /// `blight X` (CR 701.65a, 107.3a): the spell's announced X -1/-1
    /// counters on a creature the caster controls. Like `pay X life`, this
    /// frame owns the spell's X announcement.
    BlightAnnouncedX,
    /// `behold N QUALITY` (CR 701.4a): choose N permanents with the quality
    /// the caster controls, or reveal N cards with it from their hand.
    Behold {
        count: i64,
        quality: ObjectPredicate,
        action: super::KeywordActionPaymentNode,
    },
    /// `waterbend {N}` (CR 701.67a), only as the whole additional cost: the
    /// casting schema pays it as the spell's waterbend keyword cost.
    Waterbend {
        action: super::KeywordActionPaymentNode,
    },
    /// `sacrifice half the lands you control, rounded up` (CR 107.1a,
    /// 601.2f), only as the whole mandatory cost: the amount is fixed as the
    /// cost is determined and the caster chooses which lands.
    SacrificeHalfControlledLands,
    /// `ACTION X|any number of|one or more|up to N OBJECTS`: a variable
    /// number of objects chosen while casting, paid by one cost over the
    /// whole choice.
    VariableObjects {
        action: ChosenCostAction,
        count: VariableCostCount,
        candidates: ChosenCostCandidates,
    },
    /// `discard N CARDS at random` (CR 701.9b): the cards are selected at
    /// random from the caster's hand while the cost is paid.
    DiscardAtRandom { count: i64, filter: ObjectPredicate },
    /// `ACTION all OBJECTS` / `discard your hand` (CR 601.2h): every
    /// payable object when the cost is paid. Nothing is announced or
    /// chosen (CR 601.2b); an empty set pays it.
    FixedSet {
        action: ChosenCostAction,
        objects: ChosenCostCandidates,
    },
}

/// The action a variable chosen-objects cost performs on each object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChosenCostAction {
    Sacrifice,
    Discard,
    Exile,
    Tap,
    ReturnToHand,
    Reveal,
}

impl ChosenCostAction {
    /// The action of the engine's `chosenObjectsCost`.
    pub(in crate::oracle::canonical) const fn engine_action(self) -> &'static str {
        match self {
            Self::Sacrifice => "sacrifice",
            Self::Discard => "discard",
            Self::Exile => "exile",
            Self::Tap => "tap",
            Self::ReturnToHand => "returnToOwnersHand",
            Self::Reveal => "reveal",
        }
    }

    /// The verb a later `NOUN VERBed this way` restates for this cost.
    const fn restated_verb(self) -> super::CostAmountVerb {
        match self {
            Self::Sacrifice => super::CostAmountVerb::Sacrificed,
            Self::Discard => super::CostAmountVerb::Discarded,
            Self::Exile => super::CostAmountVerb::Exiled,
            Self::Tap => super::CostAmountVerb::Tapped,
            Self::ReturnToHand => super::CostAmountVerb::Returned,
            Self::Reveal => super::CostAmountVerb::Revealed,
        }
    }

    const fn mode_name(self) -> &'static str {
        match self {
            Self::Sacrifice => "sacrifice",
            Self::Discard => "discard",
            Self::Exile => "exile",
            Self::Tap => "tap",
            Self::ReturnToHand => "return",
            Self::Reveal => "reveal",
        }
    }
}

/// The number of objects of a variable chosen-objects cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum VariableCostCount {
    /// `X`: the value announced for the spell's X (CR 107.3a, 601.2b). The
    /// face's mana-X declaration produces it; card composition rejects a
    /// face without one.
    AnnouncedX,
    /// `any number of`, `one or more`, `up to N`: a number the caster
    /// announces while casting (CR 601.2b), bounded by the payable objects.
    CasterChosen { minimum: i64, maximum: Option<i64> },
}

/// The objects a variable chosen-objects cost chooses among.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ChosenCostCandidates {
    /// Permanents the caster controls.
    Permanents(ObjectQueryNode),
    /// Cards in one of the caster's zones.
    Cards {
        filter: ObjectPredicate,
        zone: PaymentOriginZone,
    },
}

impl AdditionalCostActionNode {
    /// The name of the casting mode that selects a branch starting with this
    /// action (CR 601.2b announces the chosen alternative).
    pub(in crate::oracle::canonical) fn mode_name(&self) -> &'static str {
        match self {
            Self::PayMana(_) => "payMana",
            Self::PayLife(_) | Self::PayAnnouncedXLife => "payLife",
            Self::Sacrifice { .. } | Self::SacrificeHalfControlledLands => "sacrifice",
            Self::Discard { .. } => "discard",
            Self::ExileCards { .. } => "exile",
            Self::Tap { .. } => "tap",
            Self::ReturnToHand { .. } => "return",
            Self::Reveal { .. } => "reveal",
            Self::PutCounters { .. } => "putCounters",
            Self::Blight { .. } | Self::BlightAnnouncedX => "blight",
            Self::Behold { .. } => "behold",
            Self::Waterbend { .. } => "waterbend",
            Self::VariableObjects { action, .. } => action.mode_name(),
            Self::DiscardAtRandom { .. } => "discard",
            Self::FixedSet { action, .. } => action.mode_name(),
        }
    }
}

/// The actions of one alternative, all paid (CR 118.3: no partial payment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct AdditionalCostBranchNode {
    pub actions: Vec<AdditionalCostActionNode>,
}

/// One additional-cost ability: the alternatives the caster chooses among
/// (exactly one branch when the cost has no `or`), optionally declined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct AdditionalCostFrameNode {
    /// `you may`: the caster may decline the whole cost.
    pub optional: bool,
    /// `any number of times` (squad, CR 702.157a): the one optional mana
    /// branch may be paid repeatedly; the caster announces how many times
    /// (CR 601.2b) and the spell keeps that count.
    pub repeatable: bool,
    pub branches: Vec<AdditionalCostBranchNode>,
    /// The spell's own reduction printed after the cost (CR 601.2f), whose
    /// amount may restate the number its variable payment chose.
    pub reduction: Option<super::CastingCostReductionNode>,
}

/// Structural claim: the line starts with the mandatory additional-cost
/// header of this spell. Lines naming other spells (`to cast creature
/// spells`) are a static ability of another frame.
pub(in crate::oracle::canonical) fn additional_cost_frame_starts(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> bool {
    super::has_mandatory_additional_cost_header(tokens)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Separator {
    Or,
    Comma,
    CommaOr,
}

pub(in crate::oracle::canonical) fn recognize_additional_cost_frame(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AdditionalCostFrameNode> {
    cursor.enter("additional-cost.header");
    recognize_mandatory_additional_cost_header(cursor)?;
    cursor.enter("additional-cost.optional");
    let optional = word_at(cursor, 0, "you") && word_at(cursor, 1, "may");
    if optional {
        cursor.consume_phrase(&["you", "may"])?;
    }
    let mut branches = vec![recognize_branch(cursor)?];
    let mut separators = Vec::new();
    loop {
        cursor.enter("additional-cost.connector-or-terminator");
        let separator = if word_at(cursor, 0, ",") && word_at(cursor, 1, "or") {
            cursor.consume_phrase(&[",", "or"])?;
            Separator::CommaOr
        } else if word_at(cursor, 0, ",") {
            cursor.consume(",")?;
            Separator::Comma
        } else if word_at(cursor, 0, "or") {
            cursor.consume("or")?;
            Separator::Or
        } else {
            break;
        };
        separators.push(separator);
        branches.push(recognize_branch(cursor)?);
    }
    // `A, B, or C`: commas separate alternatives only in a list closed by
    // `, or`; `A or B or C` repeats the bare connector. A comma list that is
    // not closed, or mixes both forms, has no alternative reading.
    cursor.enter("additional-cost.alternatives.list");
    let commas = separators
        .iter()
        .filter(|separator| **separator != Separator::Or)
        .count();
    cursor.require(
        commas == 0
            || (separators.last() == Some(&Separator::CommaOr)
                && separators[..separators.len() - 1]
                    .iter()
                    .all(|separator| *separator == Separator::Comma)),
        "alternatives joined by `or`, or a comma list closed by `, or`",
    )?;
    let repeatable = word_at(cursor, 0, "any")
        && word_at(cursor, 1, "number")
        && word_at(cursor, 2, "of")
        && word_at(cursor, 3, "times");
    if repeatable {
        // CR 601.2b, 702.157a: a cost paid any number of times is one
        // optional cost whose payments the caster counts; the runtime
        // repeats mana payments only.
        cursor.enter("additional-cost.repetition");
        cursor.consume_phrase(&["any", "number", "of", "times"])?;
        cursor.require(
            optional
                && branches.len() == 1
                && branches[0]
                    .actions
                    .iter()
                    .all(|action| matches!(action, AdditionalCostActionNode::PayMana(_))),
            "one optional mana additional cost paid any number of times",
        )?;
    }
    cursor.enter("additional-cost.terminator");
    cursor.consume(".")?;
    let mut frame = AdditionalCostFrameNode {
        optional,
        repeatable,
        branches,
        reduction: None,
    };
    fold_optional_announced_number(&mut frame);
    // An announced number (X or a chosen number of objects) is one decision
    // of the cast (CR 601.2b); inside an announced alternative or a
    // declinable payment it would be announced without the choice that
    // makes it apply, and two variable payments would announce it twice.
    cursor.enter("additional-cost.variable.announcement");
    let announced_numbers = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter(|action| {
            matches!(
                action,
                AdditionalCostActionNode::VariableObjects { .. }
                    | AdditionalCostActionNode::PayAnnouncedXLife
                    | AdditionalCostActionNode::BlightAnnouncedX
            )
        })
        .count();
    if announced_numbers > 1
        || (announced_numbers == 1
            && (frame.optional || frame.branches.len() > 1 || frame.repeatable))
    {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
            "one announced number of objects, in a mandatory cost without alternatives",
        ));
    }
    if word_at(cursor, 0, "(") {
        recognize_reminder(cursor, &frame)?;
    }
    if word_at(cursor, 0, "this") && word_at(cursor, 1, "spell") && word_at(cursor, 2, "costs") {
        frame.reduction = Some(recognize_payment_scaled_reduction(cursor, &frame)?);
    }
    cursor.enter("additional-cost.complete");
    cursor.finish()?;
    // CR 701.67a: waterbend is paid as the spell's waterbend keyword cost,
    // which is the whole additional cost; it has no branch or conjunct form.
    cursor.enter("additional-cost.waterbend.alone");
    let waterbends = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter(|action| matches!(action, AdditionalCostActionNode::Waterbend { .. }))
        .count();
    if waterbends > 0
        && !(frame.branches.len() == 1 && frame.branches[0].actions.len() == 1 && !frame.repeatable)
    {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
            "waterbend as the whole additional cost (a waterbend branch or conjunct has no casting schema)",
        ));
    }
    cursor.enter("additional-cost.half.alone");
    let halves = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter(|action| {
            matches!(
                action,
                AdditionalCostActionNode::SacrificeHalfControlledLands
            )
        })
        .count();
    if halves > 0
        && !(frame.branches.len() == 1
            && frame.branches[0].actions.len() == 1
            && !frame.repeatable
            && !frame.optional
            && frame.reduction.is_none())
    {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
            "a sacrifice of half the lands as the whole mandatory cost",
        ));
    }
    // The spell reads an optional cost as paid or not paid; it has no
    // reference naming which of several optional alternatives was paid.
    cursor.enter("additional-cost.optional.alternatives");
    cursor.require(
        !(frame.optional && frame.branches.len() > 1),
        "one optional additional cost (an optional choice among alternatives has no paid-branch reference)",
    )?;
    Ok(frame)
}

/// `you may ACTION any number of|one or more OBJECTS` (CR 601.2b): the
/// caster who declines announces zero objects, so the optional payment and
/// its announced number are one announcement of at least zero.
fn fold_optional_announced_number(frame: &mut AdditionalCostFrameNode) {
    if !frame.optional || frame.repeatable {
        return;
    }
    let [branch] = frame.branches.as_mut_slice() else {
        return;
    };
    if let [
        AdditionalCostActionNode::VariableObjects {
            count: VariableCostCount::CasterChosen { minimum, .. },
            ..
        },
    ] = branch.actions.as_mut_slice()
        && *minimum <= 1
    {
        *minimum = 0;
        frame.optional = false;
    }
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// `ACTION (and ACTION)*`: one alternative, paid entirely.
fn recognize_branch(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<AdditionalCostBranchNode> {
    let mut actions = Vec::new();
    loop {
        cursor.enter("additional-cost.action");
        // `pay X life`: this frame owns the spell's X announcement.
        if word_at(cursor, 0, "pay") && word_at(cursor, 1, "x") && word_at(cursor, 2, "life") {
            super::recognize_announced_x_pay_life_cost(cursor)?;
            actions.push(AdditionalCostActionNode::PayAnnouncedXLife);
        } else if word_at(cursor, 0, "blight") && word_at(cursor, 1, "x") {
            // `blight X`: the same frame-owned announcement of the spell's X.
            cursor.enter("additional-cost.action.blight-x");
            cursor.consume_phrase(&["blight", "x"])?;
            actions.push(AdditionalCostActionNode::BlightAnnouncedX);
        } else if word_at(cursor, 0, "sacrifice") && word_at(cursor, 1, "half") {
            cursor.enter("additional-cost.action.half");
            cursor.consume_phrase(&["sacrifice", "half", "the"])?;
            let collection = super::recognize_object_collection(cursor)?;
            cursor.require(
                collection.predicate == ObjectPredicate::CardType(super::ObjectCardType::Land)
                    && collection.controller == Some(ObjectControllerScope::AbilityController)
                    && !collection.exclude_source,
                "half the lands you control",
            )?;
            cursor.enter("additional-cost.action.half.rounding");
            cursor.consume_phrase(&[",", "rounded", "up"])?;
            actions.push(AdditionalCostActionNode::SacrificeHalfControlledLands);
        } else {
            let payment = recognize_payment_action(cursor)?;
            actions.push(project_payment_action(cursor, payment)?);
        }
        if word_at(cursor, 0, "and") {
            cursor.enter("additional-cost.action.conjunction");
            cursor.consume("and")?;
            continue;
        }
        return Ok(AdditionalCostBranchNode { actions });
    }
}

/// A chosen object count: a literal, bounded by the casting declaration.
/// A counter count (`put X +1/+1 counters`) has no variable casting
/// schema and stays an explicit engine gap.
fn literal_count(cursor: &mut OracleTokenCursor<'_>, count: NumericAtom) -> MachineResult<i64> {
    let count = literal_quantity(count).ok_or_else(|| {
        cursor.enter("additional-cost.action.quantity");
        cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
            "a literal number of objects chosen while casting (a declaration of X chosen objects has no casting schema)",
        )
    })?;
    cursor.enter("additional-cost.action.quantity");
    cursor.require(
        count <= MAX_CHOSEN_COST_OBJECTS,
        "a chosen-object count within the bounded casting declaration (64)",
    )?;
    Ok(count)
}

/// The casting declaration enumerates each chosen object as its own payment.
const MAX_CHOSEN_COST_OBJECTS: i64 = 64;

/// The permanents an additional cost acts on are the caster's own: the query
/// names no controller, or names the caster (`you control`).
fn caster_permanents(
    cursor: &mut OracleTokenCursor<'_>,
    filter: PaymentObjectFilter,
) -> MachineResult<ObjectQueryNode> {
    cursor.enter("additional-cost.action.permanents");
    let PaymentObjectFilter::Permanents(object) = filter else {
        return Err(cursor.fail("permanents the caster controls"));
    };
    cursor.require(
        matches!(
            object.controller,
            None | Some(ObjectControllerScope::AbilityController)
        ) && !object.exclude_source,
        "permanents the caster controls",
    )?;
    cursor.require(
        object.predicate.supports_domain(ObjectKind::Permanent)
            && object.predicate.has_nominal_head(),
        "a permanent object predicate with a nominal head",
    )?;
    cursor.enter("additional-cost.action.numeric-context");
    cursor.require(
        !object_predicate_uses_x(&object.predicate),
        "no X in the chosen-permanent predicate",
    )?;
    Ok(object)
}

fn caster_cards(
    cursor: &mut OracleTokenCursor<'_>,
    filter: PaymentObjectFilter,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("additional-cost.action.cards");
    let PaymentObjectFilter::Cards(filter) = filter else {
        return Err(cursor.fail("cards in one of the caster's zones"));
    };
    cursor.require(
        filter.supports_domain(ObjectKind::Card),
        "a card-domain operand",
    )?;
    cursor.enter("additional-cost.action.numeric-context");
    cursor.require(
        !object_predicate_uses_x(&filter),
        "no X in the chosen-card predicate",
    )?;
    Ok(filter)
}

/// How the objects of a chosen-object action are selected and counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChosenSelection {
    /// A literal number of objects the caster chooses.
    Literal(i64),
    /// X or a number the caster announces, objects the caster chooses.
    Variable(VariableCostCount),
    /// A literal number of objects selected at random while paying.
    Random(i64),
    /// `all OBJECTS`: every payable object when the cost is paid.
    All,
}

/// The objects a chosen-object action names: chosen by the caster while
/// casting (a literal, the announced X or an announced number of them), or
/// a literal number selected at random.
fn chosen_objects(
    cursor: &mut OracleTokenCursor<'_>,
    objects: PaymentObjectsNode,
) -> MachineResult<(ChosenSelection, PaymentObjectFilter)> {
    match objects {
        PaymentObjectsNode::Chosen(chosen) => {
            cursor.enter("additional-cost.action.selection");
            cursor.require(
                !chosen.exclude_source,
                "chosen objects without `another` (a spell's cost has no source permanent to exclude)",
            )?;
            let selection = match (chosen.method, chosen.count) {
                (CollectionSelectionMethod::Choice, super::CostQuantity::Exactly(count)) => {
                    match literal_quantity(count) {
                        Some(_) => ChosenSelection::Literal(literal_count(cursor, count)?),
                        None => ChosenSelection::Variable(VariableCostCount::AnnouncedX),
                    }
                }
                (CollectionSelectionMethod::Choice, super::CostQuantity::Chosen(bounds)) => {
                    // `all` fixes the set at payment, not an announcement
                    // (CR 601.2h): a fixed set, never a chosen number.
                    cursor.enter("additional-cost.action.chosen-quantity");
                    if bounds.exhaustive {
                        return Ok((ChosenSelection::All, chosen.filter));
                    }
                    cursor.require(
                        bounds.minimum >= 0
                            && bounds.maximum.is_none_or(|maximum| {
                                maximum >= bounds.minimum && maximum <= MAX_CHOSEN_COST_OBJECTS
                            }),
                        "announced bounds within the bounded casting declaration (64)",
                    )?;
                    ChosenSelection::Variable(VariableCostCount::CasterChosen {
                        minimum: bounds.minimum,
                        maximum: bounds.maximum,
                    })
                }
                (CollectionSelectionMethod::Random, super::CostQuantity::Exactly(count))
                    if literal_quantity(count).is_some() =>
                {
                    ChosenSelection::Random(literal_count(cursor, count)?)
                }
                (CollectionSelectionMethod::Random, _) => {
                    // A random selection of a number nothing announces has
                    // no producer of its count.
                    cursor.enter("additional-cost.action.random-quantity");
                    return Err(cursor.engine_gap(
                        crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
                        "a literal number of cards selected at random (a variable random payment has no count producer)",
                    ));
                }
            };
            Ok((selection, chosen.filter))
        }
        PaymentObjectsNode::Source(_) => {
            cursor.enter("additional-cost.action.source");
            Err(cursor.fail(
                "objects the caster chooses (a spell's additional cost does not act on the spell)",
            ))
        }
        // `your hand` (CR 701.9a, 402.1): every card in the caster's hand
        // when the cost is paid, the spell itself no longer one of them
        // (CR 601.2a). Only a discard reads it here.
        PaymentObjectsNode::Designated(super::DesignatedPaymentObjects::Hand) => Ok((
            ChosenSelection::All,
            PaymentObjectFilter::Cards(ObjectPredicate::ObjectKind(ObjectKind::Card)),
        )),
        PaymentObjectsNode::Designated(_) => {
            cursor.enter("additional-cost.action.designated");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
                "objects the caster chooses (a whole hand, a zone's top card or an attached permanent has no casting schema)",
            ))
        }
    }
}

/// Projects one shared payment action onto the casting cost schema.
/// Projects one shared payment action onto the casting additional-cost
/// schema; shared with optional keyword costs paid while casting (buyback).
pub(in crate::oracle::canonical) fn project_payment_action(
    cursor: &mut OracleTokenCursor<'_>,
    payment: PaymentActionNode,
) -> MachineResult<AdditionalCostActionNode> {
    cursor.enter("additional-cost.action.schema");
    match payment {
        PaymentActionNode::Pay(ResourcePaymentNode::Mana(mana)) => {
            cursor.enter("additional-cost.action.pay-mana");
            cursor.require(
                !mana.contains_variable_x(),
                "a fixed mana additional cost (an {X} additional payment has no producer here)",
            )?;
            Ok(AdditionalCostActionNode::PayMana(mana))
        }
        PaymentActionNode::Pay(ResourcePaymentNode::Life(life)) => {
            cursor.enter("additional-cost.action.pay-life");
            let amount = life.fixed_amount().ok_or_else(|| {
                cursor.fail(
                    "a fixed life additional cost (an evaluated life amount has no casting route here)",
                )
            })?;
            Ok(AdditionalCostActionNode::PayLife(amount))
        }
        PaymentActionNode::Sacrifice(objects) => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let object = caster_permanents(cursor, filter)?;
            if selection == ChosenSelection::All {
                return Ok(fixed_set(
                    ChosenCostAction::Sacrifice,
                    ChosenCostCandidates::Permanents(object),
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::Sacrifice)? {
                Ok(count) => Ok(AdditionalCostActionNode::Sacrifice { count, object }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::Sacrifice,
                    count,
                    ChosenCostCandidates::Permanents(object),
                )),
            }
        }
        PaymentActionNode::Discard(objects) => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let filter = caster_cards(cursor, filter)?;
            if let ChosenSelection::Random(count) = selection {
                return Ok(AdditionalCostActionNode::DiscardAtRandom { count, filter });
            }
            if selection == ChosenSelection::All {
                return Ok(fixed_set(
                    ChosenCostAction::Discard,
                    ChosenCostCandidates::Cards {
                        filter,
                        zone: PaymentOriginZone::Hand,
                    },
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::Discard)? {
                Ok(count) => Ok(AdditionalCostActionNode::Discard { count, filter }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::Discard,
                    count,
                    ChosenCostCandidates::Cards {
                        filter,
                        zone: PaymentOriginZone::Hand,
                    },
                )),
            }
        }
        PaymentActionNode::Exile {
            objects,
            origin: Some(zone),
        } => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let filter = caster_cards(cursor, filter)?;
            if selection == ChosenSelection::All {
                return Ok(fixed_set(
                    ChosenCostAction::Exile,
                    ChosenCostCandidates::Cards { filter, zone },
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::Exile)? {
                Ok(count) => Ok(AdditionalCostActionNode::ExileCards {
                    count,
                    filter,
                    zone,
                }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::Exile,
                    count,
                    ChosenCostCandidates::Cards { filter, zone },
                )),
            }
        }
        PaymentActionNode::Tap(objects) => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let mut object = caster_permanents(cursor, filter)?;
            // Only an untapped permanent can be tapped (CR 701.26a): the
            // shared reader treats the written status as redundant, so the
            // casting choice states it to offer only payable permanents.
            object.predicate = ObjectPredicate::Intersection(vec![
                object.predicate,
                ObjectPredicate::Status(super::ObjectStatus::Untapped),
            ]);
            if selection == ChosenSelection::All {
                return Ok(fixed_set(
                    ChosenCostAction::Tap,
                    ChosenCostCandidates::Permanents(object),
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::Tap)? {
                Ok(count) => Ok(AdditionalCostActionNode::Tap { count, object }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::Tap,
                    count,
                    ChosenCostCandidates::Permanents(object),
                )),
            }
        }
        PaymentActionNode::ReturnToHand(objects) => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let object = caster_permanents(cursor, filter)?;
            if selection == ChosenSelection::All {
                return Ok(fixed_set(
                    ChosenCostAction::ReturnToHand,
                    ChosenCostCandidates::Permanents(object),
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::ReturnToHand)? {
                Ok(count) => Ok(AdditionalCostActionNode::ReturnToHand { count, object }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::ReturnToHand,
                    count,
                    ChosenCostCandidates::Permanents(object),
                )),
            }
        }
        PaymentActionNode::Reveal {
            objects,
            origin: Some(PaymentOriginZone::Hand),
        } => {
            let (selection, filter) = chosen_objects(cursor, objects)?;
            let filter = caster_cards(cursor, filter)?;
            if selection == ChosenSelection::All {
                // A revealed set changes no zone and the casting payer
                // records no reveal of a whole set yet.
                cursor.enter("additional-cost.action.fixed-reveal");
                return Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
                    "a revealed set of cards the casting payer can reveal (a fixed revealed set has no casting payer)",
                ));
            }
            match chosen_count(cursor, selection, ChosenCostAction::Reveal)? {
                Ok(count) => Ok(AdditionalCostActionNode::Reveal { count, filter }),
                Err(count) => Ok(variable_objects(
                    ChosenCostAction::Reveal,
                    count,
                    ChosenCostCandidates::Cards {
                        filter,
                        zone: PaymentOriginZone::Hand,
                    },
                )),
            }
        }
        PaymentActionNode::PutCounters(placement) => {
            cursor.enter("additional-cost.action.put-counters");
            let CounterHolderNode::One(object) = placement.holder else {
                return Err(cursor.fail("one permanent the caster controls holding the counters"));
            };
            let count = literal_count(cursor, placement.count)?;
            let object = caster_permanents(cursor, PaymentObjectFilter::Permanents(object))?;
            Ok(AdditionalCostActionNode::PutCounters {
                counter: placement.counter,
                count,
                object,
            })
        }
        PaymentActionNode::Blight { amount } => Ok(AdditionalCostActionNode::Blight { amount }),
        PaymentActionNode::KeywordAction(action) => project_keyword_action(cursor, action),
        PaymentActionNode::Pay(ResourcePaymentNode::PlayerCounters(_))
        | PaymentActionNode::Exile { origin: None, .. }
        | PaymentActionNode::Reveal { .. }
        | PaymentActionNode::TapTotalPower(_)
        | PaymentActionNode::Untap(_)
        | PaymentActionNode::Exert(_)
        | PaymentActionNode::Mill { .. }
        | PaymentActionNode::PutInLibrary { .. }
        | PaymentActionNode::RemoveCounters(_) => {
            cursor.enter("additional-cost.action.unsupported");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
                "an additional cost the casting schema can pay (mana, life, sacrifice, discard, exile from a card zone, tap, return, reveal from hand, counters on a permanent, blight)",
            ))
        }
    }
}

/// A literal count (`Ok`) or a variable one (`Err`) of a chosen-objects
/// action. A random selection belongs to discard alone (CR 701.9b).
fn chosen_count(
    cursor: &mut OracleTokenCursor<'_>,
    selection: ChosenSelection,
    action: ChosenCostAction,
) -> MachineResult<Result<i64, VariableCostCount>> {
    match selection {
        ChosenSelection::Literal(count) => Ok(Ok(count)),
        ChosenSelection::Variable(count) => Ok(Err(count)),
        // Every arm takes a fixed set before counting (`fixed_set`).
        ChosenSelection::All => {
            cursor.enter("additional-cost.action.fixed-set");
            Err(cursor.fail("a counted number of objects (a fixed set has no count)"))
        }
        ChosenSelection::Random(_) => {
            cursor.enter("additional-cost.action.random");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
                match action {
                    ChosenCostAction::Discard => "a random discard",
                    _ => "objects the caster chooses (only a discard selects cards at random while paying)",
                },
            ))
        }
    }
}

/// `ACTION all OBJECTS` / `discard your hand`: every payable object when
/// the cost is paid (CR 601.2h), with no announcement (CR 601.2b).
fn fixed_set(action: ChosenCostAction, objects: ChosenCostCandidates) -> AdditionalCostActionNode {
    AdditionalCostActionNode::FixedSet { action, objects }
}

fn variable_objects(
    action: ChosenCostAction,
    count: VariableCostCount,
    candidates: ChosenCostCandidates,
) -> AdditionalCostActionNode {
    AdditionalCostActionNode::VariableObjects {
        action,
        count,
        candidates,
    }
}

/// The spell's own reduction printed after the cost (CR 601.2f), read by
/// the shared casting-reduction reader. The frame's one payer-chosen number
/// (`any number of`, `one or more`, `up to N`, CR 601.2b) is published as
/// the binding environment's cost-chosen slot, so the shared count grammar
/// reads `for each NOUN VERBed this way` as that number; an announced X, a
/// literal count or no variable payment publishes nothing, and a restated
/// payment then fails in the shared count reader.
fn recognize_payment_scaled_reduction(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &AdditionalCostFrameNode,
) -> MachineResult<super::CastingCostReductionNode> {
    cursor.enter("additional-cost.reduction");
    let slot = chosen_amount_slot(frame);
    let attempt =
        super::with_cost_chosen_amount(cursor, slot, super::try_recognize_casting_cost_reduction);
    let node = match attempt {
        super::CastingReductionReadAttempt::Parsed(node) => node,
        super::CastingReductionReadAttempt::FailedCommitted(failure) => return Err(failure),
        super::CastingReductionReadAttempt::NotClaimed => {
            return Err(cursor.fail("the spell's own casting-cost reduction"));
        }
    };
    cursor.enter("additional-cost.reduction.subject");
    cursor.require(
        matches!(node.subject, super::CastingReductionSubject::CurrentSpell)
            && node.condition.is_none()
            && node.target_query.is_none(),
        "an unconditional reduction of this spell",
    )?;
    Ok(node)
}

/// The payer-chosen number of the frame's one variable payment, as the
/// slot a later `this way` restates: the cost's verb and its objects'
/// predicate. The frame admits at most one variable payment.
fn chosen_amount_slot(frame: &AdditionalCostFrameNode) -> Option<super::CostChosenAmountSlot> {
    let mut chosen = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter_map(|action| match action {
            AdditionalCostActionNode::VariableObjects {
                action,
                count: VariableCostCount::CasterChosen { .. },
                candidates,
            } => Some(super::CostChosenAmountSlot {
                verb: action.restated_verb(),
                counter: None,
                predicate: Some(match candidates {
                    ChosenCostCandidates::Permanents(object) => object.predicate.clone(),
                    ChosenCostCandidates::Cards { filter, .. } => filter.clone(),
                }),
            }),
            _ => None,
        });
    let slot = chosen.next()?;
    chosen.next().is_none().then_some(slot)
}

/// A keyword action read as an additional cost (CR 701). Behold chooses or
/// reveals while casting; waterbend is paid by the waterbend keyword cost.
/// Collect evidence and forage have no casting payment yet.
fn project_keyword_action(
    cursor: &mut OracleTokenCursor<'_>,
    action: super::KeywordActionPaymentNode,
) -> MachineResult<AdditionalCostActionNode> {
    cursor.enter("additional-cost.action.keyword-action");
    match &action {
        super::KeywordActionPaymentNode::Behold { count, quality, .. } => {
            cursor.require(
                *count <= MAX_CHOSEN_COST_OBJECTS,
                "a beheld-object count within the bounded casting declaration (64)",
            )?;
            cursor.enter("additional-cost.action.numeric-context");
            cursor.require(
                !object_predicate_uses_x(quality),
                "no X in the behold quality",
            )?;
            Ok(AdditionalCostActionNode::Behold {
                count: *count,
                quality: quality.clone(),
                action,
            })
        }
        super::KeywordActionPaymentNode::Waterbend { .. } => {
            Ok(AdditionalCostActionNode::Waterbend { action })
        }
        super::KeywordActionPaymentNode::CollectEvidence { .. }
        | super::KeywordActionPaymentNode::Forage => Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::AdditionalCostAction,
            "a casting payment for collect evidence or forage (only activation costs pay them)",
        )),
    }
}

/// The printed reminder of a Blight cost restates the definition with the
/// same amount (CR 701.65a); a keyword action's reminder restates its own
/// definition with the printed parameter (`keyword_action_payment.rs`). Any
/// other reminder is not this frame's.
fn recognize_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &AdditionalCostFrameNode,
) -> MachineResult<()> {
    let keyword_actions = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter_map(|action| match action {
            AdditionalCostActionNode::Behold { action, .. }
            | AdditionalCostActionNode::Waterbend { action } => Some(action),
            _ => None,
        });
    if super::recognize_keyword_action_cost_reminder(cursor, keyword_actions).is_some() {
        return Ok(());
    }
    cursor.enter("additional-cost.reminder");
    let amounts = frame
        .branches
        .iter()
        .flat_map(|branch| &branch.actions)
        .filter_map(|action| match action {
            AdditionalCostActionNode::Blight { amount } => Some(Some(*amount)),
            AdditionalCostActionNode::BlightAnnouncedX => Some(None),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [amount] = amounts.as_slice() else {
        return Err(cursor.fail("a reminder only after one Blight cost"));
    };
    let (amount, counters) = match *amount {
        Some(1) => ("1".to_string(), "a -1/-1 counter".to_string()),
        Some(amount) => (
            amount.to_string(),
            format!(
                "{} -1/-1 counters",
                number_word(amount)
                    .ok_or_else(|| cursor.fail("a Blight amount with a number word"))?
            ),
        ),
        None => ("X".to_string(), "X -1/-1 counters".to_string()),
    };
    let renderings = [
        format!("(To blight {amount}, put {counters} on a creature you control.)"),
        format!("(You may put {counters} on a creature you control.)"),
        format!("(Put {counters} on a creature you control.)"),
    ];
    let printed = cursor.token_slice(cursor.position(), usize::MAX);
    let matched = renderings.iter().find_map(|rendering| {
        let expected = recognize_oracle_entities(rendering);
        (expected.len() <= printed.len()
            && expected
                .iter()
                .zip(printed)
                .all(|(expected, token)| token.raw.eq_ignore_ascii_case(&expected.raw)))
        .then_some(expected.len())
    });
    let length =
        cursor.require_value(matched, "the Blight reminder restating the printed amount")?;
    cursor.advance_to(cursor.position() + length)
}

pub(in crate::oracle::canonical) fn positive_literal(
    cursor: &mut OracleTokenCursor<'_>,
    expected: &str,
) -> MachineResult<i64> {
    if cursor
        .peek()
        .is_some_and(|token| token.eq_ignore_ascii_case("a") || token.eq_ignore_ascii_case("an"))
    {
        let article = cursor.peek().expect("checked article").to_string();
        cursor.consume(&article)?;
        return Ok(1);
    }
    let NumericAtom::Integer(amount) = recognize_numeric_atom(cursor)? else {
        return Err(cursor.fail(expected));
    };
    cursor.require(amount > 0, expected)?;
    Ok(amount)
}

/// The quantity slot of a counted cost action: `a`/`an` (one), a positive
/// literal, or the variable X (CR 107.3). The slot never binds X; the cost
/// parent validates that its own ability declares X before lowering.
pub(in crate::oracle::canonical) fn positive_quantity(
    cursor: &mut OracleTokenCursor<'_>,
    expected: &str,
) -> MachineResult<NumericAtom> {
    if cursor
        .peek()
        .is_some_and(|token| token.eq_ignore_ascii_case("a") || token.eq_ignore_ascii_case("an"))
    {
        let article = cursor.peek().expect("checked article").to_string();
        cursor.consume(&article)?;
        return Ok(NumericAtom::Integer(1));
    }
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(amount) => {
            cursor.require(amount > 0, expected)?;
            Ok(NumericAtom::Integer(amount))
        }
        NumericAtom::VariableX => Ok(NumericAtom::VariableX),
    }
}

/// Noun agreement of a quantity slot: only a literal one is singular.
pub(in crate::oracle::canonical) fn quantity_is_plural(count: NumericAtom) -> bool {
    count != NumericAtom::Integer(1)
}

/// The literal value of a quantity slot, when it has one.
pub(in crate::oracle::canonical) fn literal_quantity(count: NumericAtom) -> Option<i64> {
    match count {
        NumericAtom::Integer(value) => Some(value),
        NumericAtom::VariableX => None,
    }
}

#[cfg(test)]
#[path = "additional_cost_frame_tests.rs"]
mod frame_tests;
