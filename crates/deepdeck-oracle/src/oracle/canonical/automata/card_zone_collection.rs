//! Pure zone collection operands, independent of their consuming action.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardZoneOwnerNode {
    Player(LocalPlayerReference),
    TargetPlayer(TargetListNode),
    /// The same zone of every player of a population, read on resolution:
    /// `all graveyards`, `a graveyard` (any one of them), `each opponent's
    /// graveyard`, `an opponent's graveyard`. Public zones only.
    Players(PlayerSetReferenceNode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardZoneCollectionNode {
    pub zone: CardZoneName,
    pub owner: CardZoneOwnerNode,
    pub predicate: Option<ObjectPredicate>,
    /// `a|N|up to N|any number of QUERY card(s) from|in ZONE`: the acting
    /// player chooses this many matching cards on resolution (the shared
    /// selection quantity); `None` names every matching card.
    pub quantity: Option<CardSelectionQuantityNode>,
    /// `from your hand or graveyard`, `from your graveyard and/or library`:
    /// the other zones of the same owner, read as one union with `zone`.
    pub additional_zones: Vec<CardZoneName>,
    /// `... in your hand drawn this turn`: only the cards of the hand its
    /// player drew this turn (CR 121.1), whatever drew them.
    pub drawn_this_turn: bool,
    /// `all but the bottom six cards of LIBRARY`: every card of the library
    /// except the stated number at one end (CR 401.2); `None` names no
    /// exception.
    pub except_end: Option<CardLibraryEndExceptionNode>,
}

/// The cards a library collection leaves at one end (`all but the bottom
/// six cards`, `all but the top card`): the complement of the shared end
/// position within the same library (CR 401.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardLibraryEndExceptionNode {
    pub end: CardZoneEnd,
    pub count: NumericExpression,
}

/// True at `all but the top|bottom`: the complement of a library end.
fn library_end_exception_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["all", "but", "the"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
        && cursor.peek_ahead(3).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("top") || raw.eq_ignore_ascii_case("bottom")
        })
}

/// `all but the top|bottom [N] card(s) of OWNER library` (CR 401.2): every
/// card of the library except the N at the named end. The count is the
/// shared numeric grammar (`the bottom card` is one); the owner is the
/// controller (`their` in a performer frame), a declared player's, a bound
/// player's, or a population's library (`each opponent's library`), one
/// complement per library. A predicate, a chosen quantity, another zone or
/// another end word is not this collection and fails explicitly.
fn recognize_library_end_exception(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardZoneCollectionNode> {
    cursor.enter("collection.zone.all-but.head");
    cursor.consume_phrase(&["all", "but", "the"])?;
    cursor.enter("collection.zone.all-but.end");
    let end = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("top"))
    {
        cursor.consume("top")?;
        CardZoneEnd::Top
    } else {
        cursor.consume("bottom")?;
        CardZoneEnd::Bottom
    };
    cursor.enter("collection.zone.all-but.count");
    let count = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("card"))
    {
        NumericExpression::from(1)
    } else {
        let count = recognize_numeric_expression(cursor, None)?;
        if let NumericExpression::Atom(NumericAtom::Integer(value)) = &count {
            cursor.require(
                *value > 1,
                "a plural count of cards left at the library end",
            )?;
        }
        count
    };
    cursor.enter("collection.zone.all-but.noun");
    cursor.consume(if count == NumericExpression::from(1) {
        "card"
    } else {
        "cards"
    })?;
    cursor.consume("of")?;
    cursor.enter("collection.zone.all-but.owner");
    let owner = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
    {
        cursor.consume("your")?;
        CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
    } else if starts_possessive_target_player(cursor) {
        CardZoneOwnerNode::TargetPlayer(recognize_possessive_target_player(cursor)?)
    } else if let Some(player) = super::try_recognize_bound_possessive_player(cursor)? {
        CardZoneOwnerNode::Player(LocalPlayerReference::Bound(player))
    } else if let Some(players) = super::recognize_library_owner_population(cursor)? {
        CardZoneOwnerNode::Players(players)
    } else {
        return Err(cursor.fail(
            "`your`, a target player's, a bound player's or each player's library after `all but the END`",
        ));
    };
    cursor.enter("collection.zone.all-but.zone");
    cursor.consume("library")?;
    Ok(CardZoneCollectionNode {
        zone: CardZoneName::Library,
        owner,
        predicate: None,
        quantity: None,
        additional_zones: Vec::new(),
        drawn_this_turn: false,
        except_end: Some(CardLibraryEndExceptionNode { end, count }),
    })
}

/// `a|an|N|up to N|any number of ... card(s) from|in your|target player's
/// ZONE`: a quantity, a card query and `from`/`in` before the owned zone,
/// within the current sentence.
fn chosen_zone_cards_start(cursor: &OracleTokenCursor<'_>) -> bool {
    let head = cursor.peek().unwrap_or_default();
    let quantified = head.eq_ignore_ascii_case("a")
        || head.eq_ignore_ascii_case("an")
        || head.parse::<i64>().is_ok()
        || super::super::parse_number_word(head).is_some()
        // `X cards from their hand` (CR 107.3): the variable count.
        || head == "X"
        || (head.eq_ignore_ascii_case("up")
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("to")))
        || (head.eq_ignore_ascii_case("any")
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("number")));
    quantified && card_noun_then_owned_zone(cursor)
}

/// `each QUERY card in|from OWNER ZONE`: the distributive universal of a
/// named zone's matching cards (the same collection as `all ... cards`).
fn each_zone_card_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each"))
        && card_noun_then_owned_zone(cursor)
}

/// A card noun, then `from|in OWNER` before the sentence ends.
fn card_noun_then_owned_zone(cursor: &OracleTokenCursor<'_>) -> bool {
    // The card noun, then `from|in OWNER` before the sentence ends. A
    // comma of a coordinated type list (`an artifact, creature, or land
    // card`) and a postposed qualifier (`with mana value 3 or less`) stay
    // inside the noun phrase; the owner word must name an owned zone.
    let sentence = cursor.token_slice(cursor.position(), usize::MAX);
    let sentence = &sentence[..sentence
        .iter()
        .position(|token| token.raw == ".")
        .unwrap_or(sentence.len())];
    let Some(noun) = sentence.iter().position(|token| {
        token.raw.eq_ignore_ascii_case("card") || token.raw.eq_ignore_ascii_case("cards")
    }) else {
        return false;
    };
    sentence[noun + 1..].windows(2).any(|pair| {
        (pair[0].raw.eq_ignore_ascii_case("from") || pair[0].raw.eq_ignore_ascii_case("in"))
            && zone_owner_head(&pair[1].raw)
    })
}

/// A word that begins an owned-zone phrase after `from|in`: the controller,
/// a declared or populated owner, or a bound player's possessive (`that
/// player's`, `defending player's`, `its owner's`), which the shared bound
/// player resolver proves.
fn zone_owner_head(raw: &str) -> bool {
    [
        "your",
        "target",
        "a",
        "an",
        "all",
        "each",
        "that",
        "defending",
        "its",
    ]
    .iter()
    .any(|word| raw.eq_ignore_ascii_case(word))
}

/// `a graveyard`, `an opponent's graveyard`, `all graveyards`, `each
/// opponent's graveyard`, `all [your] opponents' graveyards`: the population
/// whose zones the collection reads. `None` without consuming when the
/// owner is not a population. The zone word itself is read by the caller.
fn recognize_zone_owner_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<PlayerSetReferenceNode>> {
    let opponents = |raw: &str| {
        [
            "opponent's",
            "opponent\u{2019}s",
            "opponents'",
            "opponents\u{2019}",
        ]
        .iter()
        .any(|form| raw.eq_ignore_ascii_case(form))
    };
    let head = cursor.peek().map(str::to_ascii_lowercase);
    let population = match head.as_deref() {
        Some("a")
            if cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("graveyard")) =>
        {
            cursor.consume("a")?;
            PlayerSetReferenceNode::EachPlayer
        }
        Some("an" | "each") if cursor.peek_ahead(1).is_some_and(opponents) => {
            let head = cursor.peek().unwrap_or("an").to_owned();
            cursor.consume(&head)?;
            let role = cursor.peek().unwrap_or("opponent's").to_owned();
            cursor.consume(&role)?;
            PlayerSetReferenceNode::OpponentsOfAbilityController
        }
        Some("all") => {
            cursor.consume("all")?;
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
                && cursor.peek_ahead(1).is_some_and(opponents)
            {
                cursor.consume("your")?;
            }
            if cursor.peek().is_some_and(opponents) {
                let role = cursor.peek().unwrap_or("opponents'").to_owned();
                cursor.consume(&role)?;
                PlayerSetReferenceNode::OpponentsOfAbilityController
            } else {
                PlayerSetReferenceNode::EachPlayer
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(population))
}

/// `that player's graveyard`, `defending player's graveyard`, `its
/// controller's|owner's graveyard`: a whole public zone whose holder the
/// binding environment names (CR 400.1, 404.2). Pure lookahead; the owner
/// itself is read by the shared bound-possessive resolver below.
fn bound_owner_graveyard_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize| {
        cursor
            .peek_ahead(offset)
            .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase())
    };
    let owner = match (word(0).as_deref(), word(1).as_deref()) {
        (Some("that" | "defending"), Some("player's")) => true,
        (Some("its"), Some("controller's" | "owner's")) => true,
        _ => false,
    };
    owner && word(2).as_deref() == Some("graveyard")
}

pub(in crate::oracle::canonical) fn try_recognize_card_zone_collection(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<CardZoneCollectionNode> {
    let mut trial = cursor.clone();
    if library_end_exception_starts(&trial) {
        // `all but the` claims the complement; any later failure is its own.
        return match recognize_library_end_exception(&mut trial) {
            Ok(node) => {
                trial.enter("collection.zone.complete");
                let end_position = trial.position();
                *cursor = trial;
                CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
                    node,
                    end_position,
                })
            }
            Err(failure) => CollectionOperandAttempt::FailedCommitted(failure),
        };
    }
    let explicit_cards = trial.peek().is_some_and(|v| v.eq_ignore_ascii_case("all"))
        || each_zone_card_starts(&trial);
    let direct_owner = trial
        .peek()
        .is_some_and(|v| v.eq_ignore_ascii_case("your") || v.eq_ignore_ascii_case("target"))
        || bound_owner_graveyard_starts(&trial);
    let chosen_cards = !explicit_cards && !direct_owner && chosen_zone_cards_start(&trial);
    if !explicit_cards && !direct_owner && !chosen_cards {
        return CollectionOperandAttempt::NotClaimed;
    }
    let mut committed = false;
    let result = (|| -> MachineResult<CardZoneCollectionNode> {
        trial.enter("collection.zone.predicate");
        let mut quantity = None;
        let predicate = if chosen_cards {
            trial.enter("collection.zone.quantity");
            // `a|N|up to N|any number of QUERY card(s)`: the shared object
            // noun phrase reads the count and the card query; this parent
            // type-checks both.
            let phrase = recognize_object_noun_phrase(
                &mut trial,
                ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card]),
            )?;
            let count = match phrase.determiner {
                Some(ObjectDeterminer::Chosen {
                    quantity,
                    another: false,
                }) if !phrase.exclude_source => match quantity {
                    ChosenObjectQuantity::Exactly(count) => {
                        CardSelectionQuantityNode::Exactly(count)
                    }
                    ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count),
                    ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
                },
                _ => {
                    return Err(trial.fail("`a`, a count, `up to` or `any number` of chosen cards"));
                }
            };
            trial.require(
                phrase.query.relations().is_empty() && phrase.domain == Some(ObjectKind::Card),
                "a card-domain predicate before a separate zone owner",
            )?;
            let relation = trial
                .peek()
                .filter(|r| r.eq_ignore_ascii_case("in") || r.eq_ignore_ascii_case("from"))
                .map(str::to_owned)
                .ok_or_else(|| trial.fail("in or from before an owned card zone"))?;
            trial.consume(&relation)?;
            quantity = Some(count);
            Some(phrase.query.predicate().clone())
        } else if explicit_cards {
            // `all the cards from your graveyard`: the predeterminer `all`
            // before the definite article names the same universal as `all
            // cards` (every member of the definite collection).
            let predeterminer = trial
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("all"))
                && trial
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("the"));
            if predeterminer {
                trial.enter("collection.zone.all-the");
                trial.consume_phrase(&["all", "the"])?;
            }
            let phrase = recognize_object_noun_phrase(
                &mut trial,
                ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card]),
            )?;
            trial.require(
                if predeterminer {
                    // After `all the`, only the bare plural head follows.
                    phrase.determiner.is_none()
                } else {
                    matches!(phrase.determiner, Some(ObjectDeterminer::Universal { .. }))
                } && !phrase.exclude_source,
                "`all`, `all the` or `each` cards of a zone without a source exclusion",
            )?;
            trial.require(
                phrase.query.relations().is_empty() && phrase.domain == Some(ObjectKind::Card),
                "a card-domain predicate before a separate zone owner",
            )?;
            let query = phrase.query;
            let relation = trial
                .peek()
                .filter(|r| r.eq_ignore_ascii_case("in") || r.eq_ignore_ascii_case("from"))
                .map(str::to_owned)
                .ok_or_else(|| trial.fail("in or from before an explicitly owned card zone"))?;
            trial.consume(&relation)?;
            Some(query.predicate().clone())
        } else {
            None
        };
        trial.enter("collection.zone.owner");
        let owner = if trial.peek().is_some_and(|v| v.eq_ignore_ascii_case("your")) {
            trial.consume("your")?;
            CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
        } else if let Some(player) = super::try_recognize_bound_possessive_player(&mut trial)? {
            // `from that player's graveyard`, `in its owner's hand`: the zone
            // of the player the binding environment names (CR 400.1: a
            // personal zone's holder); the zone's cards are not filtered by
            // that player's ownership or control.
            CardZoneOwnerNode::Player(LocalPlayerReference::Bound(player))
        } else if let Some(population) = recognize_zone_owner_population(&mut trial)? {
            CardZoneOwnerNode::Players(population)
        } else {
            CardZoneOwnerNode::TargetPlayer(recognize_possessive_target_player(&mut trial)?)
        };
        committed = true;
        trial.enter("collection.zone.name");
        let zone = recognize_card_zone_atom(&mut trial)?;
        // `hand or graveyard`, `hand and/or graveyard`: a coordinated zone
        // of the same owner. A connector followed by anything else is the
        // parent's (`... from your graveyard and you gain 1 life`).
        let mut additional_zones = Vec::new();
        // One coordinated list uses one connector, and `and exile it` is a
        // second instruction (`a nonland card from that player's graveyard
        // or hand and exile it`), never a third zone.
        let mut previous_connector: Option<String> = None;
        while trial.peek().is_some_and(|raw| {
            ["or", "and", "and/or"]
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word))
        }) && trial.peek_ahead(1).is_some_and(|raw| {
            ["hand", "graveyard", "library", "exile"]
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word))
        }) && !super::zone_list_ends_before_connector(&trial, previous_connector.as_deref())
        {
            trial.enter("collection.zone.coordinated");
            let connector = trial.peek().unwrap_or("or").to_owned();
            trial.consume(&connector)?;
            previous_connector = Some(connector);
            let other = recognize_card_zone_atom(&mut trial)?;
            if other != zone && !additional_zones.contains(&other) {
                additional_zones.push(other);
            }
        }
        // `two cards in your hand drawn this turn`: the draws of the turn
        // qualify the cards of one player's hand.
        let drawn_this_turn = zone == CardZoneName::Hand
            && additional_zones.is_empty()
            && ["drawn", "this", "turn"]
                .iter()
                .enumerate()
                .all(|(offset, word)| {
                    trial
                        .peek_ahead(offset)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                });
        if drawn_this_turn {
            trial.enter("collection.zone.drawn-this-turn");
            trial.require(
                matches!(owner, CardZoneOwnerNode::Player(_)),
                "one player's own hand and draws",
            )?;
            trial.consume_phrase(&["drawn", "this", "turn"])?;
        }
        // `... in your graveyard that were put there from the battlefield
        // this turn`: the shared relative slot qualifies the zone's cards.
        let predicate = if super::card_zone_relative_clause_starts(&trial) {
            let relative = super::recognize_relative_clause(&mut trial)?;
            Some(ObjectPredicate::Intersection(vec![
                predicate.unwrap_or(ObjectPredicate::ObjectKind(ObjectKind::Card)),
                relative,
            ]))
        } else {
            predicate
        };
        // `a creature card in your hand without blitz`: the shared
        // postnominal list of the cards continues after their zone.
        let predicate = match predicate {
            Some(head) => {
                trial.enter("collection.zone.postnominal");
                let plural = !matches!(
                    quantity,
                    Some(CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                        NumericAtom::Integer(1)
                    )))
                );
                Some(continue_unrelated_predicate(
                    &mut trial,
                    ObjectQueryContext::ORDINARY,
                    head,
                    plural,
                )?)
            }
            None => None,
        };
        if matches!(owner, CardZoneOwnerNode::Players(_)) {
            // Another player's hidden zone is not an open collection to
            // read or choose from (CR 400.2); only public zones admit a
            // population of owners.
            trial.enter("collection.zone.population-zone");
            trial.require(
                matches!(zone, CardZoneName::Graveyard | CardZoneName::Exile),
                "a public graveyard or exile zone for a population of owners",
            )?;
        }
        Ok(CardZoneCollectionNode {
            zone,
            owner,
            predicate,
            quantity,
            additional_zones,
            drawn_this_turn,
            except_end: None,
        })
    })();
    match result {
        Ok(node) => {
            trial.enter("collection.zone.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(f) if committed => CollectionOperandAttempt::FailedCommitted(f),
        Err(f) => CollectionOperandAttempt::RejectedCandidate(f),
    }
}

/// Where the cards of a card noun phrase are, stated after the noun (CR
/// 400.1). The location is a query domain, independent of the consumer that
/// chooses, moves, casts or counts the cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardLocationNode {
    /// `exiled with it|this NOUN|SOURCE NAME`: the cards the ability source
    /// exiled with its linked abilities (CR 607.2a), all in exile.
    LinkedExile,
}

/// `exiled with ...` after a card noun: the lookahead of the linked-exile
/// location. Pure lookahead; [`recognize_card_location`] reads it.
pub(in crate::oracle::canonical) fn card_location_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("exiled"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
}

/// Reads one card location tail. `exiled with` names the source by `it`,
/// by `this` and a registered object noun (`this artifact`, `this
/// Vehicle`), or by a name link to the current card or face (`exiled with
/// Chaos Shrine's Black Crystal`). Another object after `exiled with` (`a
/// card exiled with another creature`) is no linked exile of the source and
/// fails here.
pub(in crate::oracle::canonical) fn recognize_card_location(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardLocationNode> {
    cursor.enter("collection.location.linked-exile");
    cursor.consume_phrase(&["exiled", "with"])?;
    cursor.enter("collection.location.linked-exile.source");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
    {
        cursor.consume("it")?;
        return Ok(CardLocationNode::LinkedExile);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        cursor.consume("this")?;
        let noun = cursor
            .peek()
            .ok_or_else(|| cursor.fail("a source noun after `exiled with this`"))?
            .to_string();
        cursor.require(
            crate::oracle::characteristic_vocabulary::lookup_object_selector_lexeme(&noun)
                .is_some()
                || crate::oracle::characteristic_vocabulary::lookup_noncreature_subtype(&noun)
                    .is_some(),
            "a registered source noun after `exiled with this`",
        )?;
        cursor.consume(&noun)?;
        return Ok(CardLocationNode::LinkedExile);
    }
    let position = cursor.position();
    let source_end = cursor
        .source_names()
        .iter()
        .find(|link| {
            link.token_start == position
                && matches!(
                    link.kind,
                    crate::oracle::syntax::NameLinkKind::CurrentCard
                        | crate::oracle::syntax::NameLinkKind::CurrentFace
                )
        })
        .map(|link| link.token_end.max(link.token_start + 1));
    let end = cursor.require_value(
        source_end,
        "`it`, `this` and a source noun, or the name of this card after `exiled with`",
    )?;
    cursor.advance_to(end)?;
    Ok(CardLocationNode::LinkedExile)
}

/// `cards [you own] exiled with` at `offset`. Lexical lookahead only.
pub(in crate::oracle::canonical) fn linked_exile_card_set_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    let is = |at: usize, word: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    let owned = if is(1, "you") && is(2, "own") { 2 } else { 0 };
    is(0, "cards") && is(owned + 1, "exiled") && is(owned + 2, "with")
}

/// `cards [you own] exiled with SOURCE` (CR 607.2a, 108.3): every card the
/// source's linked abilities exiled, or only those the ability's controller
/// owns (`true`).
pub(in crate::oracle::canonical) fn recognize_linked_exile_card_set(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<bool> {
    cursor.enter("collection.linked-exile.card-set");
    cursor.consume("cards")?;
    let owned = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"));
    if owned {
        cursor.enter("collection.linked-exile.card-set.owner");
        cursor.consume_phrase(&["you", "own"])?;
    }
    let CardLocationNode::LinkedExile = recognize_card_location(cursor)?;
    Ok(owned)
}

/// Offset of `exiled with` after a card noun phrase at the cursor, within
/// the clause: the linked-exile collection as a countable (`cards exiled
/// with it`, `creature cards exiled with this artifact`). The words before
/// it must contain the card noun. Lexical lookahead only.
fn linked_exile_cards_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let card_noun = |offset: usize| {
        cursor.peek_ahead(offset).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("card") || raw.eq_ignore_ascii_case("cards")
        })
    };
    (1..10)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            let mut probe = cursor.clone();
            probe.advance_to(cursor.position() + offset).is_ok() && card_location_starts(&probe)
        })
        .filter(|offset| (0..*offset).any(card_noun))
}

/// Lexical lookahead for a linked-exile card collection at the cursor.
pub(in crate::oracle::canonical) fn linked_exile_cards_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    linked_exile_cards_offset(cursor).is_some()
}

/// `[QUERY] card(s) exiled with SOURCE` (CR 607.2a): the predicate of the
/// cards the source's linked abilities exiled. The noun is the shared
/// object collection bounded before `exiled with`, in the card domain and
/// without a controller relation; the source is the shared location tail
/// (`recognize_card_location`). Which ability exiled them is card
/// composition's pairing, not this reader's.
pub(in crate::oracle::canonical) fn recognize_linked_exile_cards(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("collection.linked-exile.cards");
    let offset = linked_exile_cards_offset(cursor)
        .ok_or_else(|| cursor.fail("a card noun followed by `exiled with`"))?;
    let end = cursor.position() + offset;
    let query = cursor.bounded(end, recognize_object_collection)?;
    cursor.enter("collection.linked-exile.card-domain");
    cursor.require(
        !query.exclude_source
            && query.controller.is_none()
            && query.predicate.has_nominal_head()
            && query.predicate.is_in_domain(ObjectKind::Card),
        "a card noun without a controller relation before `exiled with`",
    )?;
    let CardLocationNode::LinkedExile = recognize_card_location(cursor)?;
    Ok(query.predicate)
}

/// Where a card population is (CR 400.1): the named zones of a holder
/// population, or every zone but the battlefield of the cards' owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardPopulationLocationNode {
    /// `in your graveyard`, `in graveyards`, `in each player's hand`, `in
    /// your hand or graveyard`: the zones of a holder (CR 400.1). The holder
    /// is access scope, never a test of the cards' owner or controller.
    Zones {
        holders: ZoneHolderQueryNode,
        zones: Vec<CardZoneName>,
    },
    /// `you own that aren't on the battlefield` (CR 108.3): every zone but
    /// the battlefield, for the cards the ability controller owns.
    OwnedOutsideBattlefield,
}

/// A population of cards outside the battlefield named as a static subject
/// (`each creature card in your graveyard`, `cards in graveyards`, `creature
/// cards you own that aren't on the battlefield`): the shared card query
/// and the location that scopes it. A population is a query, not a choice:
/// every card that matches belongs to it while it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardPopulationNode {
    pub predicate: ObjectPredicate,
    pub location: CardPopulationLocationNode,
    /// `each QUERY card`: the distributive singular (`has`); a bare plural
    /// or `all` is plural (`have`).
    pub distributive: bool,
}

impl CardPopulationNode {
    /// The zones the population reads; `None` for every zone but the
    /// battlefield.
    pub(in crate::oracle::canonical) fn zones(&self) -> Option<&[CardZoneName]> {
        match &self.location {
            CardPopulationLocationNode::Zones { zones, .. } => Some(zones),
            CardPopulationLocationNode::OwnedOutsideBattlefield => None,
        }
    }
}

fn population_word(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(word))
}

/// `that aren't|isn't|are not|is not on the battlefield` after an owned card
/// noun: the location of the cards outside the battlefield (CR 400.1).
fn recognize_outside_battlefield_location(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("card-population.outside-battlefield");
    cursor.consume("that")?;
    if population_word(cursor, 0, "aren't") || population_word(cursor, 0, "isn't") {
        cursor.advance_to(cursor.position() + 1)?;
    } else if population_word(cursor, 0, "are") || population_word(cursor, 0, "is") {
        cursor.advance_to(cursor.position() + 1)?;
        cursor.consume("not")?;
    } else {
        return Err(cursor.fail("`aren't` or `isn't` before `on the battlefield`"));
    }
    cursor.consume_phrase(&["on", "the", "battlefield"])
}

/// `[each|all] QUERY card(s) in HOLDER ZONE[S] [POSTNOMINAL]` or `QUERY
/// card(s) you own that aren't on the battlefield`: a card population as a
/// static subject. The card query is the shared coordinated object set (its
/// heads, connectors and shared trailing qualifiers); the holder and zone
/// list are the shared zone-holder children; a postnominal qualifier after
/// the zone (`that's exactly two colors`, `without foretell`) is the shared
/// postnominal continuation. Without a location the phrase is no population
/// (a bare `creatures` stays a battlefield collection) and fails here; a
/// control relation fails because a zone holder is not a controller.
pub(in crate::oracle::canonical) fn recognize_card_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPopulationNode> {
    cursor.enter("card-population.quantifier");
    let distributive = population_word(cursor, 0, "each");
    if distributive || population_word(cursor, 0, "all") {
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("card-population.cards");
    let set = recognize_object_set_query(cursor)?;
    cursor.require(
        !set.exclude_source,
        "a card population without a source exclusion",
    )?;
    let related = set.query.into_related_query(cursor)?;
    cursor.enter("card-population.relation");
    cursor.require(
        related.objects.controller.is_none(),
        "a card population without a control relation (a zone holder is no controller)",
    )?;
    let (location, predicate) = match related.ownership {
        None => {
            cursor.enter("card-population.location");
            cursor.consume("in")?;
            let holders = recognize_zone_holder_query(cursor)?;
            let zones = recognize_card_zone_list(cursor)?;
            cursor.enter("card-population.postnominal");
            let predicate = continue_unrelated_predicate(
                cursor,
                ObjectQueryContext::ORDINARY,
                related.objects.predicate,
                !distributive,
            )?;
            (
                CardPopulationLocationNode::Zones { holders, zones },
                predicate,
            )
        }
        Some(ObjectOwnershipScope::AbilityController) => {
            recognize_outside_battlefield_location(cursor)?;
            (
                CardPopulationLocationNode::OwnedOutsideBattlefield,
                related.objects.predicate,
            )
        }
        Some(_) => {
            return Err(cursor.fail(
                "cards the ability controller owns, the one owner a population outside the battlefield names",
            ));
        }
    };
    cursor.enter("card-population.domain");
    cursor.require(
        predicate.is_in_domain(ObjectKind::Card)
            && crate::oracle::canonical::effects::domain_filter_is_representable(&predicate),
        "a card noun (`card`, `cards`) whose Boolean filter preserves its domain",
    )?;
    Ok(CardPopulationNode {
        predicate,
        location,
        distributive,
    })
}

#[cfg(test)]
#[path = "card_zone_collection_tests.rs"]
mod tests;
