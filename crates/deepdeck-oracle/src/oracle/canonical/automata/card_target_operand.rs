//! Declaration-time targeted card collections. Pure query, never a resolution choice.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardTargetZoneOwner {
    Player(LocalPlayerReference),
    AnyPlayer,
    OnePlayer,
    /// `from an opponent's graveyard`: one opponent's zone (CR 109.5); every
    /// declared card shares that owner.
    Opponent,
    /// `from target player's graveyard`, `from target opponent's graveyard`:
    /// the zone of a player the same action declares before its cards (CR
    /// 115.1, 601.2c). Always a declared player.
    TargetPlayer(RelatedPlayer),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardTargetOperandNode {
    /// Literal or `X` bounds. When `unbounded` is set the maximum is not
    /// read: `any number of target ... cards` declares zero or more.
    pub cardinality: ExpressedTargetCardinality,
    pub predicate: ObjectPredicate,
    pub zone: CardZoneName,
    pub owner: CardTargetZoneOwner,
    /// `another target ... card`: the ability's source card is not a
    /// candidate (CR 109.5), even after it moved to that zone.
    pub exclude_source: bool,
    /// `any number of target ...` (CR 601.2c): no upper bound.
    pub unbounded: bool,
    /// Who picks the declared cards: the controller, or the game for a slot
    /// `chosen at random`, or an opponent for a slot `of an opponent's
    /// choice` (CR 115.1, 601.2c). The legal targets are the same; the
    /// declaration lowering carries the chooser (`lower_target_chooser`).
    pub chooser: TargetChooser,
}

impl CardTargetOperandNode {
    /// The shared count node of this declaration.
    pub(in crate::oracle::canonical) fn count(&self) -> TargetCount {
        if self.unbounded {
            return TargetCount {
                minimum: NumericExpression::Atom(self.cardinality.minimum),
                maximum: TargetCountBound::Unbounded,
            };
        }
        TargetCount::from_atoms(self.cardinality)
    }
}

/// Whether one comparison operand is closed at declaration: a literal, the
/// declared `X` of the face (mana value only, the established producer), or
/// the ability source's power or toughness, which the engine binds into the
/// candidate filter when targets are chosen and rechecked (CR 601.2c,
/// 608.2b; `source_bound_operands`), from last known information once the
/// source left the battlefield (CR 608.2h).
fn declaration_comparison_is_closed(
    left: SelectorNumericProperty,
    right: &NumericExpression,
) -> bool {
    match right {
        NumericExpression::Atom(NumericAtom::Integer(_)) => true,
        NumericExpression::Atom(NumericAtom::VariableX) => {
            left == SelectorNumericProperty::ManaValue
        }
        NumericExpression::ObjectProperty {
            object: LocalObjectReference::SourceSelf,
            property: NumericObjectProperty::Power | NumericObjectProperty::Toughness,
        } => true,
        _ => false,
    }
}

// Capability proof, not another predicate evaluator. A card in a graveyard
// is read through its printed characteristics (CR 400.7, 109.3): its colors,
// its color count and its printed power, toughness and mana value are the
// definition view every card-candidate matcher evaluates. A choice made later,
// on resolution, is not available to a declaration.
pub(in crate::oracle::canonical) fn declaration_predicate_is_closed(
    predicate: &ObjectPredicate,
) -> bool {
    match predicate {
        ObjectPredicate::NumericComparison { left, right, .. } => {
            declaration_comparison_is_closed(*left, right)
        }
        ObjectPredicate::Color(_) | ObjectPredicate::ColorQuantity(_) => true,
        // A declaration cannot read a choice made later, on resolution.
        ObjectPredicate::ChosenCreatureType | ObjectPredicate::ChosenColor => false,
        ObjectPredicate::Intersection(items) | ObjectPredicate::Union(items) => {
            items.iter().all(declaration_predicate_is_closed)
        }
        ObjectPredicate::Not(item) => declaration_predicate_is_closed(item),
        ObjectPredicate::Qualifier(qualifier) => !qualifier.uses_x(),
        ObjectPredicate::IsCommander
        | ObjectPredicate::IsToken
        | ObjectPredicate::CardType(_)
        | ObjectPredicate::Subtype(_)
        | ObjectPredicate::CharacteristicBatch(_)
        | ObjectPredicate::Supertype(_)
        | ObjectPredicate::ExactManaCost(_)
        | ObjectPredicate::HasKeyword(_)
        | ObjectPredicate::Status(_)
        | ObjectPredicate::Designation(_)
        | ObjectPredicate::OwnedByAbilityController { .. }
        | ObjectPredicate::PermanentCard
        | ObjectPredicate::HasCounter(_)
        | ObjectPredicate::Relation(_)
        | ObjectPredicate::ObjectKind(_) => true,
    }
}

/// The owner and zone of a card origin after its `from`/`in` relation
/// (`your graveyard`, `an opponent's graveyard`, `a graveyard`,
/// `graveyards`). Shared by declared card targets and by card-domain
/// restrictions such as `Enchant creature card in a graveyard` (CR 303.4a);
/// only the graveyard is a proved declaration domain.
pub(in crate::oracle::canonical) fn read_card_zone_origin(
    trial: &mut OracleTokenCursor<'_>,
) -> MachineResult<(CardTargetZoneOwner, CardZoneName)> {
    trial.enter("card-target.source-owner");
    let (owner, plural) = match trial.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("your") => {
            trial.consume("your")?;
            (
                CardTargetZoneOwner::Player(LocalPlayerReference::Controller),
                false,
            )
        }
        Some("an")
            if trial.peek_ahead(1).is_some_and(|raw| {
                raw.eq_ignore_ascii_case("opponent's")
                    || raw.eq_ignore_ascii_case("opponent\u{2019}s")
            }) =>
        {
            trial.consume("an")?;
            let possessive = trial.peek().unwrap_or("opponent's").to_owned();
            trial.consume(&possessive)?;
            (CardTargetZoneOwner::Opponent, false)
        }
        Some("a") => {
            trial.consume("a")?;
            if trial
                .peek()
                .is_some_and(|s| s.eq_ignore_ascii_case("single"))
            {
                trial.consume("single")?;
            }
            (CardTargetZoneOwner::OnePlayer, false)
        }
        Some("any") => {
            trial.consume("any")?;
            (CardTargetZoneOwner::AnyPlayer, false)
        }
        Some("graveyards") => (CardTargetZoneOwner::AnyPlayer, true),
        Some("target")
            if trial.peek_ahead(1).is_some_and(|raw| {
                ["player's", "opponent's"]
                    .contains(&raw.replace('\u{2019}', "'").to_ascii_lowercase().as_str())
            }) =>
        {
            let environment = installed_binding_environment(trial);
            let effect_index = trial.require_value(
                environment.effect_index,
                "an action of an effect program that declares the zone's player",
            )?;
            let site = trial.position();
            let opponent = trial
                .peek_ahead(1)
                .is_some_and(|raw| raw.to_ascii_lowercase().starts_with("opponent"));
            trial.advance_to(site + 2)?;
            (
                CardTargetZoneOwner::TargetPlayer(RelatedPlayer::DeclaredTarget {
                    binding: PlayerBinding(effect_index),
                    opponent,
                    site,
                }),
                false,
            )
        }
        // `from that player's graveyard`, `from defending player's
        // graveyard`: the player the binding environment names (the
        // player the triggering event records), through the shared
        // bound-possessive reader.
        Some("that" | "defending") => {
            let player = try_recognize_bound_possessive_player(trial)?
                .ok_or_else(|| trial.fail("a bound possessive zone owner"))?;
            (
                CardTargetZoneOwner::Player(LocalPlayerReference::Bound(player)),
                false,
            )
        }
        _ => {
            return Err(trial.fail("an explicit source zone owner, a single zone, or graveyards"));
        }
    };
    trial.enter("card-target.source-zone");
    if !plural {
        trial.require(
            !trial
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("graveyards")),
            "a singular card zone after a singular owner/article",
        )?;
    }
    let zone_start = trial.checkpoint();
    let zone = if plural {
        trial.consume("graveyards")?;
        CardZoneName::Graveyard
    } else {
        recognize_card_zone_atom(trial)?
    };
    if zone != CardZoneName::Graveyard {
        let mut diagnostic = trial.clone();
        diagnostic.rollback(zone_start);
        diagnostic.enter("card-target.source-capability");
        return Err(diagnostic
            .fail("a proved graveyard targeting domain; hidden-zone targets remain unpromoted"));
    }
    Ok((owner, zone))
}

/// The declared head of one card target slot: `target`, `another target`,
/// `N target`, `up to N target`, `X target`, `any number of target`.
struct CardTargetHead {
    cardinality: ExpressedTargetCardinality,
    exclude_source: bool,
    unbounded: bool,
}

/// One coordinated card target slot before its shared origin: its declared
/// head and the card query it names.
struct CardTargetBranch {
    head: CardTargetHead,
    predicate: ObjectPredicate,
    chooser: TargetChooser,
}

/// The shared declared-count child of one card target slot, through its
/// `target` word.
fn read_card_target_head(trial: &mut OracleTokenCursor<'_>) -> MachineResult<CardTargetHead> {
    trial.enter("card-target.cardinality");
    let mut exclude_source = false;
    let mut unbounded = false;
    let cardinality = if trial
        .peek()
        .is_some_and(|s| s.eq_ignore_ascii_case("target"))
    {
        ExpressedTargetCardinality::EXACTLY_ONE
    } else if trial
        .peek()
        .is_some_and(|s| s.eq_ignore_ascii_case("another"))
    {
        trial.consume("another")?;
        exclude_source = true;
        ExpressedTargetCardinality::EXACTLY_ONE
    } else {
        let count = recognize_target_count(trial)?;
        if count.is_unbounded() {
            unbounded = true;
            let NumericExpression::Atom(minimum) = count.minimum else {
                return Err(trial.fail("a literal lower bound for an unbounded card target"));
            };
            ExpressedTargetCardinality {
                minimum,
                // Never read while `unbounded` is set.
                maximum: minimum,
            }
        } else {
            count
                .atoms()
                .ok_or_else(|| trial.fail("a literal or X count of declared card targets"))?
        }
    };
    if trial
        .peek()
        .is_some_and(|s| s.eq_ignore_ascii_case("other"))
    {
        trial.consume("other")?;
        exclude_source = true;
    }
    trial.consume("target")?;
    Ok(CardTargetHead {
        cardinality,
        exclude_source,
        unbounded,
    })
}

/// The card query of one slot (`instant card`, `creature cards each with
/// mana value 2 or less`): a card-domain predicate with no controller. The
/// zone it is declared in is read once, after the last slot.
fn read_card_target_query(
    trial: &mut OracleTokenCursor<'_>,
    head: &CardTargetHead,
) -> MachineResult<ObjectPredicate> {
    trial.enter("card-target.query");
    let quota = if head.unbounded {
        NumericExpression::Atom(NumericAtom::VariableX)
    } else {
        NumericExpression::Atom(head.cardinality.maximum)
    };
    let query = recognize_object_noun_query(trial, ObjectQueryContext::shared_quota(&quota))?
        .into_object_query(trial)?;
    trial.require(
        query.predicate.is_in_domain(ObjectKind::Card) && query.controller.is_none(),
        "a card-domain predicate separate from its source zone owner",
    )?;
    trial.require(
        crate::oracle::canonical::effects::domain_filter_is_representable(&query.predicate),
        "a target filter preserving Boolean domain identities",
    )?;
    Ok(query.predicate)
}

/// The width of the connector that opens another card target slot of the
/// same declaration (`and`, `,`, `, and`), when a target head follows it.
/// Pure lookahead; the slot reader validates the head and its query.
fn card_target_slot_continuation(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let width = if word(0, ",") && word(1, "and") {
        2
    } else if word(0, ",") || word(0, "and") {
        1
    } else {
        return None;
    };
    let mut probe = cursor.clone();
    probe.advance_to(probe.position() + width).ok()?;
    starts_explicit_target_slot(&probe).then_some(width)
}

/// One declared card target slot followed by its explicit origin (`target
/// creature card from your graveyard`). A coordination of several slots is
/// refused here, without moving the cursor: only
/// [`try_recognize_card_target_operands`] represents it.
pub(in crate::oracle::canonical) fn try_recognize_card_target_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<CardTargetOperandNode> {
    let mut trial = cursor.clone();
    match try_recognize_card_target_operands(&mut trial) {
        CollectionOperandAttempt::Recognized(fragment) => {
            let mut slots = fragment.node;
            if slots.len() != 1 {
                return CollectionOperandAttempt::RejectedCandidate(
                    trial.fail("one declared card target slot"),
                );
            }
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
                node: slots.pop().expect("one card target slot"),
                end_position: fragment.end_position,
            })
        }
        CollectionOperandAttempt::FailedCommitted(failure) => {
            CollectionOperandAttempt::FailedCommitted(failure)
        }
        CollectionOperandAttempt::RejectedCandidate(failure) => {
            CollectionOperandAttempt::RejectedCandidate(failure)
        }
        CollectionOperandAttempt::NotClaimed => CollectionOperandAttempt::NotClaimed,
    }
}

/// Declared card target slots sharing one written origin (CR 115.1,
/// 601.2c): `up to one target creature card and up to one target land card
/// from your graveyard`, `target artifact card, target land card, and target
/// enchantment card from your graveyard`. Each slot keeps its own count and
/// query; the trailing origin names the zone of every slot, which no slot
/// states itself (a slot with its own zone or controller is never joined to
/// a later one). A qualifier written after the shared zone would scope only
/// the last head or every head without proof, so a list refuses it.
pub(in crate::oracle::canonical) fn try_recognize_card_target_operands(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<Vec<CardTargetOperandNode>> {
    let mut trial = cursor.clone();
    let mut committed = false;
    let result = (|| -> MachineResult<Vec<CardTargetOperandNode>> {
        let head = read_card_target_head(&mut trial)?;
        let predicate = read_card_target_query(&mut trial, &head)?;
        let mut branches = vec![CardTargetBranch {
            head,
            predicate,
            chooser: TargetChooser::Controller,
        }];
        // Whether each connector read so far contained `and`.
        let mut conjunctions = Vec::new();
        while let Some(width) = card_target_slot_continuation(&trial) {
            trial.enter("card-target.list.continuation");
            conjunctions.push(
                trial
                    .token_slice(trial.position(), trial.position() + width)
                    .iter()
                    .any(|token| token.raw.eq_ignore_ascii_case("and")),
            );
            trial.advance_to(trial.position() + width)?;
            let head = read_card_target_head(&mut trial)?;
            let predicate = read_card_target_query(&mut trial, &head)?;
            branches.push(CardTargetBranch {
                head,
                predicate,
                chooser: TargetChooser::Controller,
            });
        }
        // `A, B, and C`: commas separate the slots and `and` closes the list
        // before its last slot; any other connector run is no coordination
        // this reader proves.
        if let Some((last, middle)) = conjunctions.split_last() {
            trial.enter("card-target.list.closing-connector");
            trial.require(
                *last && middle.iter().all(|conjunction| !conjunction),
                "`and` before the last coordinated card target slot, commas between the others",
            )?;
        }
        // An explicit `from ZONE` origin commits the card-target reading:
        // the declaration is in that zone, never a battlefield permanent.
        // `from ZONE` and the location tail `in ZONE` (`target instant card
        // in your graveyard`) state the same declared zone.
        let relation = trial
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("from") || raw.eq_ignore_ascii_case("in"))
            .map(str::to_owned);
        committed = relation.is_some();
        trial.enter("card-target.query-capability");
        for branch in &branches {
            trial.require(
                declaration_predicate_is_closed(&branch.predicate),
                "a proved card-declaration predicate (no AnyZone P/T, color or resolution numeric context)",
            )?;
        }
        trial.enter("card-target.source-relation");
        trial.consume(relation.as_deref().unwrap_or("from"))?;
        committed = true;
        let (owner, zone) = read_card_zone_origin(&mut trial)?;
        if let [branch] = branches.as_mut_slice() {
            // `target creature card in your graveyard that was put there from
            // the battlefield this turn`: the shared relative slot qualifies
            // the cards of the zone the operand just named (`there`), as
            // after a zone collection. Only the zone-history clause every
            // card-target matcher evaluates is claimed; any other relative
            // after the zone is this operand's explicit failure, never the
            // end of the operand.
            if super::card_zone_history_clause_starts(&trial) {
                trial.enter("card-target.zone-history");
                let relative = super::recognize_relative_clause(&mut trial)?;
                branch.predicate =
                    ObjectPredicate::Intersection(vec![branch.predicate.clone(), relative]);
            }
            // `target artifact card in your graveyard with lesser mana
            // value`: the shared postnominal list continues after the zone
            // the operand read; the declaration still evaluates only closed
            // predicates.
            let plural =
                branch.head.unbounded || branch.head.cardinality.maximum != NumericAtom::Integer(1);
            branch.predicate = super::continue_unrelated_predicate(
                &mut trial,
                ObjectQueryContext::ORDINARY,
                branch.predicate.clone(),
                plural,
            )?;
            trial.enter("card-target.postnominal-capability");
            trial.require(
                declaration_predicate_is_closed(&branch.predicate),
                "a proved card-declaration predicate (no AnyZone P/T, color or resolution numeric context)",
            )?;
            // `target instant or sorcery card from your graveyard chosen at
            // random`: the slot's chooser, the shared selection tail.
            branch.chooser = recognize_card_target_chooser(&mut trial)?;
        } else {
            // `... and target land card from your graveyard with mana value
            // 2 or less`: whether the qualifier scopes the last head or
            // every coordinated head is not decided here.
            trial.enter("card-target.list.trailing-qualifier");
            trial.require(
                !trial.peek().is_some_and(|raw| {
                    ["with", "without", "that", "which", "named"]
                        .iter()
                        .any(|word| raw.eq_ignore_ascii_case(word))
                }),
                "no qualifier after the zone shared by coordinated card target slots",
            )?;
        }
        trial.enter("card-target.tail");
        super::refuse_unread_relative_tail(&mut trial)?;
        Ok(branches
            .into_iter()
            .map(|branch| CardTargetOperandNode {
                cardinality: branch.head.cardinality,
                predicate: branch.predicate,
                zone,
                owner,
                exclude_source: branch.head.exclude_source,
                unbounded: branch.head.unbounded,
                chooser: branch.chooser,
            })
            .collect())
    })();
    match result {
        Ok(node) => {
            trial.enter("card-target.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(failure) if committed => CollectionOperandAttempt::FailedCommitted(failure),
        Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
    }
}

/// The chooser of one declared card target slot, read by the shared
/// selection tail (`selection_method.rs`): the game for `chosen at random`,
/// an opponent for `of an opponent's choice`, the controller for the
/// redundant `of your choice` (CR 115.1, 601.2c). A delegated or random
/// chooser exists only on a declaration of an effect program, whose
/// lowering carries it onto the declaration; any other chooser (`of their
/// choice`, `of target opponent's choice`) fails here.
fn recognize_card_target_chooser(
    trial: &mut OracleTokenCursor<'_>,
) -> MachineResult<TargetChooser> {
    use super::source_sacrifice::atomic_action::selection_method::{
        ObjectSelectionChooser, object_selection_chooser_at, recognize_object_selection_chooser,
    };
    let Some((_, chooser)) = object_selection_chooser_at(trial) else {
        return Ok(TargetChooser::Controller);
    };
    trial.enter("card-target.chooser");
    let chooser = match chooser {
        ObjectSelectionChooser::Controller => TargetChooser::Controller,
        ObjectSelectionChooser::Random => TargetChooser::AtRandom,
        ObjectSelectionChooser::AnOpponent => {
            TargetChooser::DelegatedTo(TargetChooserPlayer::AnOpponent)
        }
        ObjectSelectionChooser::ActingPlayer | ObjectSelectionChooser::TargetOpponent => {
            return Err(trial.fail(
                "`chosen at random`, `of an opponent's choice` or `of your choice` for a declared card",
            ));
        }
    };
    if chooser != TargetChooser::Controller {
        trial.require(
            installed_binding_environment(trial).effect_index.is_some(),
            "a delegated or random target chooser of an action of an effect program",
        )?;
    }
    recognize_object_selection_chooser(trial)?;
    Ok(chooser)
}

/// The card operand of declared card targets: one slot keeps its historical
/// node, coordinated slots sharing one origin form a target list.
pub(in crate::oracle::canonical) fn try_recognize_card_targets_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<CardOperandNode> {
    match try_recognize_card_target_operands(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            let mut slots = fragment.node;
            let node = if slots.len() == 1 {
                CardOperandNode::Targets(slots.pop().expect("one card target slot"))
            } else {
                CardOperandNode::TargetList(slots)
            };
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
                node,
                end_position: fragment.end_position,
            })
        }
        CollectionOperandAttempt::FailedCommitted(failure) => {
            CollectionOperandAttempt::FailedCommitted(failure)
        }
        CollectionOperandAttempt::RejectedCandidate(failure) => {
            CollectionOperandAttempt::RejectedCandidate(failure)
        }
        CollectionOperandAttempt::NotClaimed => CollectionOperandAttempt::NotClaimed,
    }
}

pub(in crate::oracle::canonical) fn try_recognize_target_card_action(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<CardActionNode> {
    let mut trial = cursor.clone();
    let Some(verb) = trial
        .peek()
        .filter(|s| matches!(s.to_ascii_lowercase().as_str(), "put" | "return" | "exile"))
        .map(str::to_owned)
    else {
        return CollectionOperandAttempt::NotClaimed;
    };
    if let Err(failure) = trial.consume(&verb) {
        return CollectionOperandAttempt::RejectedCandidate(failure);
    }
    let cards = match try_recognize_card_targets_operand(&mut trial) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::FailedCommitted(failure) => {
            return CollectionOperandAttempt::FailedCommitted(failure);
        }
        CollectionOperandAttempt::RejectedCandidate(failure) => {
            return CollectionOperandAttempt::RejectedCandidate(failure);
        }
        CollectionOperandAttempt::NotClaimed => return CollectionOperandAttempt::NotClaimed,
    };
    // `return target card ... to your hand or onto the battlefield`: a put
    // or return reads the shared per-card destination choice (CR 608.2d).
    let destination = if verb.eq_ignore_ascii_case("exile") {
        recognize_card_action_destination(&mut trial, &verb)
    } else {
        super::recognize_card_move_destination_choice(&mut trial)
    };
    let destination = match destination {
        Ok(destination) => destination,
        Err(failure) => return CollectionOperandAttempt::FailedCommitted(failure),
    };
    let end_position = trial.position();
    *cursor = trial;
    CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
        node: CardActionNode::Move { cards, destination },
        end_position,
    })
}

#[cfg(test)]
#[path = "card_target_operand_tests.rs"]
mod tests;
