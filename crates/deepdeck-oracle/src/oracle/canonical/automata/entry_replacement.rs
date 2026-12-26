use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalObjectReference, ObjectCastConditionNode, ObjectCastStatus, ObjectPredicate,
    PermanentEffectReference, ReplacementDestination, ReplacementObjectBinding,
    WouldEnterBattlefieldEventNode, ZoneReplacementNode, recognize_object_query,
};
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WouldEnterState {
    Article,
    Object,
    Modal,
    Event,
    OptionalDestination,
    Complete,
}

/// Recognizes `a|an OBJECT would enter [the battlefield]` as a replacement
/// event. The surrounding replacement envelope owns the leading `if`.
pub(in crate::oracle::canonical) fn recognize_would_enter_battlefield_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<WouldEnterBattlefieldEventNode> {
    let mut state = WouldEnterState::Article;
    let mut object = None;
    loop {
        state = match state {
            WouldEnterState::Article => {
                cursor.enter("replacement.event.would-enter.article");
                let article = cursor
                    .peek()
                    .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
                    .ok_or_else(|| cursor.fail("`a` or `an` before an entering object"))?
                    .to_string();
                cursor.consume(&article)?;
                WouldEnterState::Object
            }
            WouldEnterState::Object => {
                cursor.enter("replacement.event.would-enter.object");
                let query = recognize_object_query(cursor)?;
                cursor.require(
                    query.controller.is_none(),
                    "an entering-object predicate without a controller qualifier",
                )?;
                cursor.require(
                    query.denotes_battlefield_permanents(),
                    "a permanent object predicate",
                )?;
                object = Some(query.predicate);
                WouldEnterState::Modal
            }
            WouldEnterState::Modal => {
                cursor.enter("replacement.event.would-enter.modal");
                cursor.consume("would")?;
                WouldEnterState::Event
            }
            WouldEnterState::Event => {
                cursor.enter("replacement.event.would-enter.event");
                let event = cursor.consume_type("eventWord")?;
                cursor.require(event.raw.eq_ignore_ascii_case("enter"), "the `enter` event")?;
                WouldEnterState::OptionalDestination
            }
            WouldEnterState::OptionalDestination => {
                cursor.enter("replacement.event.would-enter.optional-destination");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
                {
                    cursor.consume_phrase(&["the", "battlefield"])?;
                }
                WouldEnterState::Complete
            }
            WouldEnterState::Complete => {
                cursor.enter("replacement.event.would-enter.complete");
                return Ok(WouldEnterBattlefieldEventNode {
                    object: cursor.require_value(object, "an entering-object predicate")?,
                    binding: ReplacementObjectBinding::EventObject,
                });
            }
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotCastState {
    Connector,
    Object,
    Predicate,
    Complete,
}

/// Recognizes `and it wasn't cast`, retaining the parent event's object
/// binding instead of reparsing or guessing the anaphor.
pub(in crate::oracle::canonical) fn recognize_object_not_cast_condition(
    cursor: &mut OracleTokenCursor<'_>,
    object: ReplacementObjectBinding,
) -> MachineResult<ObjectCastConditionNode> {
    let mut state = NotCastState::Connector;
    loop {
        state = match state {
            NotCastState::Connector => {
                cursor.enter("replacement.condition.not-cast.connector");
                cursor.consume("and")?;
                NotCastState::Object
            }
            NotCastState::Object => {
                cursor.enter("replacement.condition.not-cast.object");
                cursor.consume("it")?;
                NotCastState::Predicate
            }
            NotCastState::Predicate => {
                cursor.enter("replacement.condition.not-cast.predicate");
                let predicate = cursor.consume_type("negativePredicateWord")?;
                cursor.require(
                    predicate.raw.eq_ignore_ascii_case("wasn't")
                        || predicate.raw.eq_ignore_ascii_case("wasn’t"),
                    "the `wasn't` cast-status predicate",
                )?;
                cursor.consume("cast")?;
                NotCastState::Complete
            }
            NotCastState::Complete => {
                cursor.enter("replacement.condition.not-cast.complete");
                return Ok(ObjectCastConditionNode {
                    object,
                    status: ObjectCastStatus::NotCast,
                });
            }
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExileInsteadState {
    Separator,
    Action,
    Object,
    Instead,
    Complete,
}

/// Recognizes `, exile it instead` as a destination replacement over the
/// object bound by a preceding event.
pub(in crate::oracle::canonical) fn recognize_exile_instead_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    object: ReplacementObjectBinding,
) -> MachineResult<ZoneReplacementNode> {
    let mut state = ExileInsteadState::Separator;
    loop {
        state = match state {
            ExileInsteadState::Separator => {
                cursor.enter("replacement.zone.separator");
                cursor.consume(",")?;
                ExileInsteadState::Action
            }
            ExileInsteadState::Action => {
                cursor.enter("replacement.zone.action");
                let action = cursor.consume_type("actionWord")?;
                cursor.require(
                    is_verb_form(&action.raw, VerbLemma::Exile, VerbForm::Base),
                    "the `exile` action",
                )?;
                ExileInsteadState::Object
            }
            ExileInsteadState::Object => {
                cursor.enter("replacement.zone.object");
                cursor.consume("it")?;
                ExileInsteadState::Instead
            }
            ExileInsteadState::Instead => {
                cursor.enter("replacement.zone.instead");
                cursor.consume("instead")?;
                ExileInsteadState::Complete
            }
            ExileInsteadState::Complete => {
                cursor.enter("replacement.zone.complete");
                return Ok(ZoneReplacementNode {
                    object,
                    destination: ReplacementDestination::Exile,
                });
            }
        };
    }
}

/// The action of a counted entry body (CR 614.12, 614.1c): what the
/// entering permanent's controller does to any number of objects as the
/// permanent enters, before the entering state reads how many it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EntryCountedVerb {
    /// `sacrifice any number of PERMANENTS` (CR 701.21a; Devour, CR 702.82a).
    Sacrifice,
    /// `reveal any number of CARDS from your hand` (CR 701.16a; Amplify,
    /// CR 702.38a). The revealed cards stay in the hand.
    Reveal,
    /// `discard any number of CARDS` (CR 701.9a), from the hand.
    Discard,
}

impl EntryCountedVerb {
    /// The restated participle of `NOUN VERBed this way` this action produces.
    pub(in crate::oracle::canonical) const fn result_verb(self) -> super::ActionResultVerb {
        match self {
            Self::Sacrifice => super::ActionResultVerb::Sacrificed,
            Self::Reveal => super::ActionResultVerb::Revealed,
            Self::Discard => super::ActionResultVerb::Discarded,
        }
    }

    const fn lemma(self) -> VerbLemma {
        match self {
            Self::Sacrifice => VerbLemma::Sacrifice,
            Self::Reveal => VerbLemma::Reveal,
            Self::Discard => VerbLemma::Discard,
        }
    }
}

/// `[you may] VERB any number of OBJECTS.` read as the source enters: the
/// first sentence of a counted entry body (`As this creature enters, you may
/// sacrifice any number of creatures. This creature enters with two +1/+1
/// counters on it for each creature sacrificed this way.`). The objects are
/// the shared noun phrase (permanents the controller controls) or the
/// shared card-zone collection (cards in the controller's hand); the
/// entering-state sentence that follows is the shared entry reader, whose
/// `for each NOUN VERBed this way` restates this action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryCountedActionNode {
    /// `you may`: choosing no object is always legal for `any number`;
    /// the permission only restates it (CR 107.1c).
    pub optional: bool,
    pub verb: EntryCountedVerb,
    /// The predicate of the chosen objects, in their zone.
    pub objects: ObjectPredicate,
    /// `You can't reveal this card or any other cards that are entering the
    /// battlefield at the same time as this card.` (CR 702.38a): lowered as
    /// the decision's `excludesSimultaneouslyEntering`; the runtime removes
    /// the whole simultaneously entering batch from the candidates.
    pub excludes_entering_cards: bool,
}

fn entry_word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn counted_verb_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<EntryCountedVerb> {
    let raw = cursor.peek_ahead(offset)?;
    [
        EntryCountedVerb::Sacrifice,
        EntryCountedVerb::Reveal,
        EntryCountedVerb::Discard,
    ]
    .into_iter()
    .find(|verb| is_verb_form(raw, verb.lemma(), VerbForm::Base))
}

/// Lexical lookahead: `[you may] sacrifice|reveal|discard any number of` after the
/// separator of an `As SOURCE enters,` frame.
pub(in crate::oracle::canonical) fn entry_counted_action_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let offset = if entry_word_at(cursor, 0, "you") && entry_word_at(cursor, 1, "may") {
        2
    } else {
        0
    };
    counted_verb_at(cursor, offset).is_some()
        && entry_word_at(cursor, offset + 1, "any")
        && entry_word_at(cursor, offset + 2, "number")
        && entry_word_at(cursor, offset + 3, "of")
}

/// The end of the current sentence (the next `.`), for a bounded child.
fn sentence_end(cursor: &OracleTokenCursor<'_>) -> usize {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if raw == "." {
            break;
        }
        offset += 1;
    }
    cursor.position() + offset
}

/// Reads `[you may] VERB any number of OBJECTS.` with the source as the
/// clause subject, so a relative `with it` names the entering permanent.
pub(in crate::oracle::canonical) fn recognize_entry_counted_action(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EntryCountedActionNode> {
    cursor.enter("replacement.entry-action.permission");
    let optional = entry_word_at(cursor, 0, "you") && entry_word_at(cursor, 1, "may");
    if optional {
        cursor.consume_phrase(&["you", "may"])?;
    }
    cursor.enter("replacement.entry-action.verb");
    let verb = counted_verb_at(cursor, 0);
    let verb = cursor.require_value(
        verb,
        "`sacrifice`, `reveal` or `discard` made as the source enters",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    let end = sentence_end(cursor);
    let objects = super::with_clause_subject(
        cursor,
        Some(PermanentEffectReference::Source(
            LocalObjectReference::SourceSelf,
        )),
        |cursor| match verb {
            EntryCountedVerb::Sacrifice => cursor.bounded(end, recognize_sacrificed_permanents),
            EntryCountedVerb::Reveal => cursor.bounded(end, recognize_revealed_hand_cards),
            EntryCountedVerb::Discard => cursor.bounded(end, recognize_discarded_cards),
        },
    )?;
    cursor.enter("replacement.entry-action.terminator");
    cursor.consume(".")?;
    Ok(EntryCountedActionNode {
        optional,
        verb,
        objects,
        excludes_entering_cards: false,
    })
}

/// `any number of PERMANENTS` the controller sacrifices (CR 701.21a): the
/// shared object noun phrase in the permanent domain, chosen on entry,
/// without a target, a source exclusion or another controller.
fn recognize_sacrificed_permanents(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("replacement.entry-action.sacrificed");
    let phrase = super::recognize_object_noun_phrase(
        cursor,
        super::ObjectNounPhraseExpectation::in_domains(&[super::ObjectKind::Permanent]),
    )?;
    cursor.require(
        matches!(
            phrase.determiner,
            Some(super::ObjectDeterminer::Chosen {
                quantity: super::ChosenObjectQuantity::AnyNumber,
                another: false,
            })
        ) && !phrase.exclude_source,
        "`any number of` permanents chosen as the source enters",
    )?;
    cursor.require(
        phrase.query.relations().is_empty(),
        "a sacrificed-permanent predicate without a controller or relation (the controller sacrifices its own permanents)",
    )?;
    Ok(phrase.query.predicate().clone())
}

/// `any number of CARDS from your hand [that ...]` the controller reveals
/// (CR 701.16a): the shared card-zone collection of the controller's hand.
fn recognize_revealed_hand_cards(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("replacement.entry-action.revealed");
    let node = match super::try_recognize_card_zone_collection(cursor) {
        super::CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        super::CollectionOperandAttempt::FailedCommitted(failure)
        | super::CollectionOperandAttempt::RejectedCandidate(failure) => return Err(failure),
        super::CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("any number of cards from your hand"));
        }
    };
    cursor.require(
        node.zone == super::CardZoneName::Hand
            && node.additional_zones.is_empty()
            && node.owner
                == super::CardZoneOwnerNode::Player(super::LocalPlayerReference::Controller)
            && node.quantity == Some(super::CardSelectionQuantityNode::AnyNumber),
        "`any number of` cards from the controller's own hand",
    )?;
    Ok(node
        .predicate
        .unwrap_or(ObjectPredicate::ObjectKind(super::ObjectKind::Card)))
}

/// `any number of CARDS` the controller discards (CR 701.9a): a discard is
/// always from the hand, so the shared card selector states no zone.
fn recognize_discarded_cards(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectPredicate> {
    cursor.enter("replacement.entry-action.discarded");
    cursor.consume_phrase(&["any", "number", "of"])?;
    super::recognize_search_card_selector(cursor, true)
}

/// Reads the entering-state sentence that restates the counted action: its
/// `for each NOUN VERBed this way` is the shared action-result count, read
/// as the second action of the entry body, whose only earlier action is
/// the counted one. The parent's lowering proves the restated verb.
pub(in crate::oracle::canonical) fn read_with_entry_action_result<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = super::installed_binding_environment(cursor);
    environment.effect_index = Some(1);
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let result = read(cursor);
    cursor.replace_binding_environment(enclosing);
    result
}

/// `You can't reveal this card or any other cards that are entering the
/// battlefield at the same time as this card.` after a counted reveal
/// (CR 702.38a). Read only after a reveal, as the body's last sentence.
///
/// The prohibited verb restates the counted action. Its object is the
/// source itself coordinated with the other cards that the shared relative
/// clause relates to the source by the pending entry event (`that are
/// entering the battlefield at the same time as ANCHOR`); the anchor must
/// be the source. Another verb, object, relation or anchor is not the
/// exclusion this action records and fails here.
pub(in crate::oracle::canonical) fn recognize_entering_cards_restriction(
    cursor: &mut OracleTokenCursor<'_>,
    action: &mut EntryCountedActionNode,
) -> MachineResult<()> {
    cursor.enter("replacement.entry-action.restriction");
    if cursor.peek().is_none() {
        return Ok(());
    }
    cursor.require(
        action.verb == EntryCountedVerb::Reveal,
        "a restriction of the revealed cards only after a counted reveal",
    )?;
    cursor.consume_phrase(&["you", "can't"])?;
    cursor.enter("replacement.entry-action.restriction.verb");
    cursor.require(
        counted_verb_at(cursor, 0) == Some(action.verb),
        "the verb of the counted entry action",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.enter("replacement.entry-action.restriction.source");
    let names = cursor.source_names().to_vec();
    let source = super::recognize_source_reference(cursor, &names, None)?;
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the entering source itself",
    )?;
    cursor.enter("replacement.entry-action.restriction.others");
    cursor.consume_phrase(&["or", "any", "other", "cards"])?;
    let relation = super::recognize_relative_clause(cursor)?;
    cursor.enter("replacement.entry-action.restriction.relation");
    cursor.require(
        matches!(
            &relation,
            ObjectPredicate::Relation(super::ObjectRelation::Related(super::RelatedObject {
                kind: super::ObjectRelationKind::EnteringBattlefieldWith,
                anchor: super::RelationAnchor::Object(PermanentEffectReference::Source(
                    LocalObjectReference::SourceSelf
                )),
            }))
        ),
        "the cards entering the battlefield at the same time as the source",
    )?;
    cursor.enter("replacement.entry-action.restriction.terminator");
    cursor.consume(".")?;
    action.excludes_entering_cards = true;
    Ok(())
}

#[cfg(test)]
#[path = "entry_replacement_tests.rs"]
mod tests;
