use super::super::{MachineResult, OracleTokenCursor};
use super::card_collection_operand::{
    CardCollectionReferenceNode, CollectionOperandAttempt, try_recognize_card_collection_reference,
};
use super::{
    ChosenObjectQuantity, NumericAtom, NumericExpression, ObjectDeterminer, ObjectKind,
    ObjectPredicate, ObjectQueryContext, RecognizedEffectFragment, continue_unrelated_predicate,
    recognize_object_determiner, recognize_object_noun_query,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardSelectionQuantityNode {
    Exactly(NumericExpression),
    UpTo(NumericExpression),
    AnyNumber,
    /// Every member, with no player choice: `all creature cards from among them`
    /// or `all cards revealed this way`. `except_cast` is the relative clause
    /// `that weren't cast [this way]`: the members a preceding resolution-time
    /// cast of the same program did not cast (CR 608.2c). The lowerer proves
    /// that cast action exists.
    All {
        except_cast: bool,
    },
}

/// The action verb that produced a collection and is restated as `VERBed this way`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardCollectionVerb {
    Revealed,
    Exiled,
    /// `milled this way`, `the milled cards` (CR 701.13a): the cards a mill
    /// of this program put into a graveyard.
    Milled,
}

impl CardCollectionVerb {
    /// The past participle restating the producing verb.
    pub(in crate::oracle::canonical) fn participle(self) -> &'static str {
        match self {
            Self::Revealed => "revealed",
            Self::Exiled => "exiled",
            Self::Milled => "milled",
        }
    }

    /// The restating participle `raw` spells, if any.
    fn at(raw: &str) -> Option<Self> {
        [Self::Revealed, Self::Exiled, Self::Milled]
            .into_iter()
            .find(|verb| raw.eq_ignore_ascii_case(verb.participle()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardSelectionOperandNode {
    pub quantity: CardSelectionQuantityNode,
    pub predicate: Option<ObjectPredicate>,
    pub from: CardCollectionReferenceNode,
    /// `VERBed this way` restating the producer of the antecedent collection
    /// (`all cards revealed this way`, `a spell from among cards exiled this
    /// way`). The lowerer proves the scope's collection came from that verb.
    pub via: Option<CardCollectionVerb>,
    /// `a random creature card from among them`: the game picks the cards
    /// with its replayable random source instead of the acting player (CR
    /// 608.2d). The same candidates and quantity as the player's choice.
    pub random: bool,
    /// `a creature card and/or a land card from among them`: separately
    /// headed card phrases, each its own choice of one card (CR 608.2d);
    /// `predicate` is then their union. `None` for one shared quantity.
    pub slots: Option<CardSelectionSlots>,
}

/// How the separately headed card phrases of one selection combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardSelectionSlotJoin {
    /// `a creature card and a land card`: one card of each phrase.
    Each,
    /// `a creature card and/or a land card`: one card of any of the
    /// phrases, at least one card in all when one can be chosen.
    AnyOrAll,
}

/// The phrases of a selection of one card per phrase (`an Angel card, a
/// Demon card, and/or a Dragon card`), in written order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardSelectionSlots {
    pub predicates: Vec<ObjectPredicate>,
    pub join: CardSelectionSlotJoin,
}

/// `, a|an`, `and a|an`, `and/or a|an`, `, and a|an`, `, and/or a|an` at the
/// cursor: another separately headed card phrase of a selection list. Pure
/// lookahead.
fn selection_slot_separator_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 0;
    if cursor.peek() == Some(",") {
        offset += 1;
    }
    if cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("and/or"))
    {
        offset += 1;
    }
    offset > 0
        && cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
}

/// `a creature card and/or a land card`, `an Angel card, a Demon card,
/// and/or a Dragon card`: after the selection's `a|an`, a list of
/// separately headed card phrases, each read by the shared card-phrase
/// reader (CR 608.2d). The final connector names how the phrases combine;
/// earlier items are separated by commas. `None` consumes nothing: one
/// phrase, or one shared quantity, is the ordinary query's.
fn recognize_selection_slots(
    trial: &mut OracleTokenCursor<'_>,
    quantity: &CardSelectionQuantityNode,
) -> MachineResult<Option<CardSelectionSlots>> {
    if !matches!(
        quantity,
        CardSelectionQuantityNode::Exactly(NumericExpression::Atom(NumericAtom::Integer(1)))
    ) {
        return Ok(None);
    }
    let mut probe = trial.clone();
    let Ok(first) = super::recognize_search_card_alternatives(&mut probe, false) else {
        return Ok(None);
    };
    if !selection_slot_separator_starts(&probe) {
        return Ok(None);
    }
    probe.enter("collection.selection.slots");
    let mut predicates = vec![first];
    let join = loop {
        probe.require(
            selection_slot_separator_starts(&probe),
            "a list separator before the next card phrase, ending with `and` or `and/or`",
        )?;
        if probe.peek() == Some(",") {
            probe.consume(",")?;
        }
        let connector = probe
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("and/or"))
            .map(str::to_ascii_lowercase);
        if let Some(connector) = &connector {
            probe.consume(connector)?;
        }
        let article = probe.peek().unwrap_or_default().to_owned();
        probe.consume(&article)?;
        probe.enter("collection.selection.slots.phrase");
        predicates.push(super::recognize_search_card_alternatives(
            &mut probe, false,
        )?);
        match connector.as_deref() {
            Some("and/or") => break CardSelectionSlotJoin::AnyOrAll,
            Some(_) => break CardSelectionSlotJoin::Each,
            None => {}
        }
    };
    *trial = probe;
    Ok(Some(CardSelectionSlots { predicates, join }))
}

/// `that weren't cast [this way]` / `not cast this way` after a restated
/// collection: the members a preceding cast of the program left uncast.
/// Pure lookahead first; the clause is consumed only when it is complete.
pub(in crate::oracle::canonical) fn recognize_uncast_relative_clause(
    trial: &mut OracleTokenCursor<'_>,
) -> MachineResult<bool> {
    let negated_past = |raw: &str| {
        ["weren't", "weren\u{2019}t", "wasn't", "wasn\u{2019}t"]
            .iter()
            .any(|form| raw.eq_ignore_ascii_case(form))
    };
    fn word(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    }
    let relative = word(trial, 0, "that")
        && trial.peek_ahead(1).is_some_and(negated_past)
        && word(trial, 2, "cast");
    // The reduced form always restates its producer: `not cast this way`.
    let reduced = word(trial, 0, "not")
        && word(trial, 1, "cast")
        && word(trial, 2, "this")
        && word(trial, 3, "way");
    if !relative && !reduced {
        return Ok(false);
    }
    trial.enter("collection.selection.uncast-relative");
    if relative {
        trial.consume("that")?;
        let negation = trial.peek().unwrap_or_default().to_owned();
        trial.consume(&negation)?;
    } else {
        trial.consume("not")?;
    }
    trial.consume("cast")?;
    if word(trial, 0, "this") && word(trial, 1, "way") {
        trial.consume_phrase(&["this", "way"])?;
    }
    Ok(true)
}

/// `cards exiled|revealed this way` without a determiner: the bare plural
/// restates the whole producing collection, like `all cards VERBed this way`.
fn bare_this_way_collection_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("cards"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| CardCollectionVerb::at(raw).is_some())
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(3)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("way"))
}

/// Whether `of` at the cursor introduces a bound collection (`of them`,
/// `of those cards`) rather than a quantified noun phrase. Pure lookahead.
fn of_names_collection_reference(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut probe = cursor.clone();
    if probe.consume("of").is_err() {
        return false;
    }
    matches!(
        try_recognize_card_collection_reference(&mut probe),
        CollectionOperandAttempt::Recognized(_)
    )
}

/// `revealed|exiled|milled this way` at the cursor. Pure lookahead.
pub(in crate::oracle::canonical) fn this_way_verb_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| CardCollectionVerb::at(raw).is_some())
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("way"))
}

/// `revealed|exiled|milled this way`: the verb restating a collection's producer.
pub(in crate::oracle::canonical) fn recognize_this_way_verb(
    trial: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardCollectionVerb> {
    trial.enter("collection.selection.this-way");
    let verb = trial
        .peek()
        .and_then(CardCollectionVerb::at)
        .ok_or_else(|| trial.fail("`revealed`, `exiled` or `milled` before `this way`"))?;
    trial.consume(verb.participle())?;
    trial.consume_phrase(&["this", "way"])?;
    Ok(verb)
}

/// `the milled cards` or `[the] cards VERBed this way` after `from among`:
/// the scope's antecedent collection restated by its producing verb (CR
/// 608.2c). The prenominal participle is read only for `milled`: `the
/// revealed cards` and `the exiled cards` keep their own collection
/// references (the latest reveal, the program's or a linked exile). `None`
/// consumes nothing.
pub(in crate::oracle::canonical) fn try_recognize_restated_producer(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardCollectionVerb>> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(cursor, 0, "the") && word(cursor, 1, "milled") && word(cursor, 2, "cards") {
        cursor.enter("collection.selection.restated-producer");
        cursor.consume_phrase(&["the", "milled", "cards"])?;
        return Ok(Some(CardCollectionVerb::Milled));
    }
    let article = word(cursor, 0, "the");
    let mut probe = cursor.clone();
    if article {
        probe.consume("the")?;
    }
    if !bare_this_way_collection_starts(&probe) {
        return Ok(None);
    }
    cursor.enter("collection.selection.restated-producer");
    if article {
        cursor.consume("the")?;
    }
    cursor.consume("cards")?;
    recognize_this_way_verb(cursor).map(Some)
}

/// The postnominal items after the collection a selection chooses from
/// (`a card from it with mana value 4 or greater`, `a creature card from
/// among them with flying`): the shared object-query list continued after
/// the location the selection read, composed with the predicate read before
/// it. A bare collection (`one of them`) has no head to continue.
fn continue_selection_predicate(
    trial: &mut OracleTokenCursor<'_>,
    predicate: Option<ObjectPredicate>,
    quantity: &CardSelectionQuantityNode,
) -> MachineResult<Option<ObjectPredicate>> {
    let Some(head) = predicate else {
        return Ok(None);
    };
    trial.enter("collection.selection.postnominal");
    let plural = !matches!(
        quantity,
        CardSelectionQuantityNode::Exactly(NumericExpression::Atom(NumericAtom::Integer(1)))
    );
    continue_unrelated_predicate(trial, ObjectQueryContext::ORDINARY, head, plural).map(Some)
}

pub(in crate::oracle::canonical) type CardSelectionOperandAttempt =
    CollectionOperandAttempt<CardSelectionOperandNode>;

/// Quantity and query are independent children. No declaration or binding is minted here.
pub(in crate::oracle::canonical) fn try_recognize_card_selection_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> CardSelectionOperandAttempt {
    // `exile two of them` after the program chose permanents: members of
    // that chosen set (the shared partitive operand), not observed cards.
    if super::partitive_names_chosen_set(cursor) {
        return CollectionOperandAttempt::NotClaimed;
    }
    let mut trial = cursor.clone();
    let mut committed = false;
    let result = (|| -> MachineResult<CardSelectionOperandNode> {
        trial.enter("collection.selection.quantity");
        if bare_this_way_collection_starts(&trial) {
            // `cards exiled this way [that weren't cast]`: the restated scope.
            trial.consume("cards")?;
            let via = recognize_this_way_verb(&mut trial)?;
            committed = true;
            let except_cast = recognize_uncast_relative_clause(&mut trial)?;
            return Ok(CardSelectionOperandNode {
                quantity: CardSelectionQuantityNode::All { except_cast },
                predicate: None,
                from: CardCollectionReferenceNode::Antecedent,
                via: Some(via),
                random: false,
                slots: None,
            });
        }
        // The shared object determiner reads the quantity; a phrase without
        // a selection determiner is not this operand (no numeric misread).
        let quantity = match recognize_object_determiner(&mut trial)? {
            Some(ObjectDeterminer::Chosen {
                quantity,
                another: false,
            }) => match quantity {
                ChosenObjectQuantity::Exactly(count) => CardSelectionQuantityNode::Exactly(count),
                ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count),
                ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
            },
            // `each creature card milled this way`: the distributive
            // universal names every member, as `all` does; the collection's
            // cards are acted on together by the one action.
            Some(ObjectDeterminer::Universal { .. }) => {
                CardSelectionQuantityNode::All { except_cast: false }
            }
            _ => {
                trial.enter("collection.selection.quantity.determiner");
                return Err(trial.fail(
                    "a selection quantity: `a`, a count, `up to` a count, `any number`, `all` or `each`",
                ));
            }
        };
        // `a random creature card from among them` (CR 608.2d): the random
        // selection mode of an exact chosen quantity, as for a hidden zone.
        let random = trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("random"));
        if random {
            trial.enter("collection.selection.random-determiner");
            trial.require(
                matches!(quantity, CardSelectionQuantityNode::Exactly(_)),
                "an exact number of cards picked at random",
            )?;
            trial.consume("random")?;
        }
        trial.enter("collection.selection.predicate-or-source");
        // `put one into your hand and the other into your graveyard`: a bare
        // count before the destination names that many members of the
        // observed collection (the elided `of them`).
        if matches!(
            quantity,
            CardSelectionQuantityNode::Exactly(_) | CardSelectionQuantityNode::UpTo(_)
        ) && trial.peek().is_some_and(|raw| {
            ["into", "onto", "on"]
                .iter()
                .any(|relation| raw.eq_ignore_ascii_case(relation))
        }) {
            trial.enter("collection.selection.elided-collection");
            return Ok(CardSelectionOperandNode {
                quantity,
                predicate: None,
                from: CardCollectionReferenceNode::Antecedent,
                via: None,
                random,
                slots: None,
            });
        }
        let mut quantity = quantity;
        let mut slots = None;
        let mut via = None;
        let mut zone_source = false;
        let mut linked_source = false;
        let predicate = if matches!(quantity, CardSelectionQuantityNode::All { .. })
            && trial
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("cards"))
            && trial
                .peek_ahead(1)
                .is_some_and(|raw| CardCollectionVerb::at(raw).is_some())
        {
            trial.consume("cards")?;
            via = Some(recognize_this_way_verb(&mut trial)?);
            committed = true;
            quantity = CardSelectionQuantityNode::All {
                except_cast: recognize_uncast_relative_clause(&mut trial)?,
            };
            None
        } else if trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
            && !(matches!(quantity, CardSelectionQuantityNode::AnyNumber)
                && !of_names_collection_reference(&trial))
        {
            trial.consume("of")?;
            committed = true;
            None
        } else {
            // `any number of QUERY cards from among them`: `of` introduces
            // the quantified noun phrase, not a collection reference.
            if matches!(quantity, CardSelectionQuantityNode::AnyNumber)
                && trial
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
            {
                trial.consume("of")?;
            }
            // A comma continues a coordinated type list (`an artifact,
            // instant, or sorcery card`); any other comma is the parent's.
            // A counted selection owns one quota for its whole predicate:
            // separately headed quantities (`a creature card and/or a land
            // card`) are independent choices, never one union of one card.
            // Those phrases, each with its own `a|an`, are the slots of
            // the selection, read before the shared-quota query.
            slots = recognize_selection_slots(&mut trial, &quantity)?;
            let predicate = match &slots {
                // Each phrase is a `card` phrase of the shared card-phrase
                // reader: the card domain by construction.
                Some(slots) => ObjectPredicate::Union(slots.predicates.clone()),
                None => {
                    let context = match &quantity {
                        CardSelectionQuantityNode::Exactly(count)
                        | CardSelectionQuantityNode::UpTo(count) => {
                            ObjectQueryContext::shared_quota(count)
                        }
                        _ => ObjectQueryContext::ORDINARY,
                    };
                    let query = recognize_object_noun_query(&mut trial, context)?;
                    trial.require(
                        query.relations().is_empty(),
                        "an unscoped predicate over the bound card collection",
                    )?;
                    trial.require(
                        query.predicate().is_in_domain(ObjectKind::Card),
                        "an explicit card-domain predicate",
                    )?;
                    query.predicate().clone()
                }
            };
            trial.enter("collection.selection.source-relation");
            if slots.is_some() {
                // One card per phrase from one bound collection.
                trial.enter("collection.selection.slots.source");
                trial.require(
                    trial
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
                        && trial
                            .peek_ahead(1)
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("among")),
                    "`from among` a bound collection after separately headed card phrases",
                )?;
            }
            if matches!(quantity, CardSelectionQuantityNode::All { .. })
                && !super::card_location_starts(&trial)
                && this_way_verb_starts(&trial)
            {
                via = Some(recognize_this_way_verb(&mut trial)?);
                quantity = CardSelectionQuantityNode::All {
                    except_cast: recognize_uncast_relative_clause(&mut trial)?,
                };
            } else if !super::card_location_starts(&trial) && this_way_verb_starts(&trial) {
                // `any number of creature cards milled this way`: the
                // restated producer names the antecedent scope the quantity
                // chooses from (CR 608.2c).
                via = Some(recognize_this_way_verb(&mut trial)?);
            } else if trial
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
                && trial
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
            {
                // `from it`: the pronoun names a collection only through a
                // singular zone noun (`their hand`); the lowerer proves it.
                trial.consume_phrase(&["from", "it"])?;
                zone_source = true;
            } else if super::card_location_starts(&trial) {
                // `a creature card exiled with this artifact`: the shared
                // card-location tail names the source's linked exile (CR
                // 607.2a) as the collection chosen from.
                match super::recognize_card_location(&mut trial)? {
                    super::CardLocationNode::LinkedExile => linked_source = true,
                }
            } else {
                trial.consume_phrase(&["from", "among"])?;
                // `from among the milled cards`, `from among the cards
                // milled this way`: the antecedent restated by its producer.
                via = try_recognize_restated_producer(&mut trial)?;
            }
            committed = true;
            Some(predicate)
        };
        if zone_source {
            let predicate = continue_selection_predicate(&mut trial, predicate, &quantity)?;
            return Ok(CardSelectionOperandNode {
                quantity,
                predicate,
                from: CardCollectionReferenceNode::Zone,
                via: None,
                random,
                slots: None,
            });
        }
        if linked_source {
            let predicate = continue_selection_predicate(&mut trial, predicate, &quantity)?;
            return Ok(CardSelectionOperandNode {
                quantity,
                predicate,
                from: CardCollectionReferenceNode::Linked,
                via: None,
                random,
                slots: None,
            });
        }
        if via.is_some() {
            // `VERBed this way` restates the antecedent scope itself.
            return Ok(CardSelectionOperandNode {
                quantity,
                predicate,
                from: CardCollectionReferenceNode::Antecedent,
                via,
                random,
                slots,
            });
        }
        trial.enter("collection.selection.source");
        let from = match try_recognize_card_collection_reference(&mut trial) {
            CollectionOperandAttempt::Recognized(fragment) => fragment.node,
            CollectionOperandAttempt::FailedCommitted(f)
            | CollectionOperandAttempt::RejectedCandidate(f) => return Err(f),
            CollectionOperandAttempt::NotClaimed => {
                return Err(trial.fail("a bound card collection reference"));
            }
        };
        // `any number of cards exiled with this creature`: after `of`, the
        // collection reference may restate the source's linked exile or the
        // exiled cards, which the lowerer's selection source reads like a
        // bound collection; other roles (`it`, `the rest`) are no collection.
        trial.require(
            from == CardCollectionReferenceNode::Antecedent
                || (matches!(
                    from,
                    CardCollectionReferenceNode::Linked | CardCollectionReferenceNode::Exiled
                ) && matches!(quantity, CardSelectionQuantityNode::AnyNumber)),
            "the antecedent collection after of/from among",
        )?;
        // A postnominal item after the collection would qualify every
        // slot's phrase at once; the slots keep their own qualifiers only.
        let predicate = if slots.is_some() {
            predicate
        } else {
            continue_selection_predicate(&mut trial, predicate, &quantity)?
        };
        Ok(CardSelectionOperandNode {
            quantity,
            predicate,
            from,
            via: None,
            random,
            slots,
        })
    })();
    match result {
        Ok(mut node) => {
            if let Err(failure) = recognize_postfix_random_selection(&mut trial, &mut node) {
                return CollectionOperandAttempt::FailedCommitted(failure);
            }
            trial.enter("collection.selection.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(f) if committed => CollectionOperandAttempt::FailedCommitted(f),
        Err(f) => CollectionOperandAttempt::RejectedCandidate(f),
    }
}

/// `exile four of them at random`, `choose one of them at random` (CR
/// 608.2d): the postfix random selection mode of an exact chosen quantity,
/// the same mode the `a random card` determiner states. Read by the shared
/// selection-method child after the operand's own tail; nothing is consumed
/// when it does not follow.
fn recognize_postfix_random_selection(
    trial: &mut OracleTokenCursor<'_>,
    node: &mut CardSelectionOperandNode,
) -> MachineResult<()> {
    let at_random = trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("at"))
        && trial
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("random"));
    if !at_random {
        return Ok(());
    }
    trial.enter("collection.selection.random-postfix");
    trial.require(
        !node.random,
        "one random selection mode, not `random` and `at random`",
    )?;
    trial.require(
        matches!(node.quantity, CardSelectionQuantityNode::Exactly(_)),
        "an exact number of cards picked at random",
    )?;
    let method =
        super::source_sacrifice::atomic_action::selection_method::recognize_postfix_selection_method(
            trial,
        )?;
    node.random =
        method == super::source_sacrifice::atomic_action::selection_method::CollectionSelectionMethod::Random;
    Ok(())
}

#[cfg(test)]
#[path = "card_selection_operand_tests.rs"]
mod tests;
