use super::super::{MachineFailure, OracleTokenCursor};
use super::{
    CardPopulationNode, KeywordAtomNode, ObjectCardType, ObjectPredicate, ObjectQueryNode,
    PopulationKeywordNode, TargetingProhibitionNode, recognize_card_population,
    recognize_keyword_atom_reminder_annotation, recognize_object_collection,
    recognize_population_keyword, recognize_population_keyword_cost_amendment,
    recognize_population_keyword_reminder, recognize_standalone_keyword_list,
    recognize_targeting_prohibition, targeting_prohibition_starts,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct StaticCollectionKeywordGrantNode {
    pub objects: ObjectQueryNode,
    pub keywords: Vec<KeywordAtomNode>,
    pub exclude_source: bool,
}

pub(in crate::oracle::canonical) enum StaticCollectionKeywordRecognition {
    Parsed(StaticCollectionKeywordGrantNode),
    NotClaimed,
    UnsupportedEnvelope(MachineFailure),
    Failed(MachineFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticCollectionKeywordState {
    Objects,
    Predicate,
    Keywords,
    Terminator,
    Annotation,
    Complete,
}

#[derive(Default)]
struct StaticCollectionKeywordFrame {
    objects: Option<ObjectQueryNode>,
    keywords: Vec<KeywordAtomNode>,
    exclude_source: bool,
    quoted: bool,
}

/// One persistent collection predicate, not a temporary effect or a condition.
/// The shared collection and keyword children own their own Boolean/list
/// connectors. Only a completely consumed envelope commits this static node.
pub(in crate::oracle::canonical) fn try_recognize_static_collection_keyword_grant(
    cursor: &mut OracleTokenCursor<'_>,
) -> StaticCollectionKeywordRecognition {
    let checkpoint = cursor.checkpoint();
    let mut state = StaticCollectionKeywordState::Objects;
    let mut frame = StaticCollectionKeywordFrame::default();

    loop {
        state = match state {
            StaticCollectionKeywordState::Objects => {
                cursor.enter("static.collection-keyword.objects");
                let objects = match recognize_object_collection(cursor) {
                    Ok(objects) => objects,
                    Err(_) => {
                        cursor.rollback(checkpoint);
                        return StaticCollectionKeywordRecognition::NotClaimed;
                    }
                };
                frame.exclude_source = objects.exclude_source;
                frame.objects = Some(objects);
                StaticCollectionKeywordState::Predicate
            }
            StaticCollectionKeywordState::Predicate => {
                cursor.enter("static.collection-keyword.predicate");
                let Some(predicate) = cursor.peek().filter(|raw| {
                    raw.eq_ignore_ascii_case("have") || raw.eq_ignore_ascii_case("has")
                }) else {
                    cursor.rollback(checkpoint);
                    return StaticCollectionKeywordRecognition::NotClaimed;
                };
                let predicate = predicate.to_string();
                if let Err(failure) = cursor.consume(&predicate) {
                    return StaticCollectionKeywordRecognition::Failed(failure);
                }
                let Some(objects) = frame.objects.as_ref() else {
                    return StaticCollectionKeywordRecognition::Failed(
                        cursor.fail("a populated collection subject"),
                    );
                };
                if let Err(failure) = cursor.require(
                    objects.denotes_battlefield_permanents(),
                    "a collection explicitly anchored in the battlefield-permanent domain",
                ) {
                    return StaticCollectionKeywordRecognition::Failed(failure);
                }
                StaticCollectionKeywordState::Keywords
            }
            StaticCollectionKeywordState::Keywords => {
                cursor.enter("static.collection-keyword.keywords");
                frame.quoted = cursor.peek() == Some("\"");
                if frame.quoted {
                    if let Err(failure) = cursor.consume("\"") {
                        return StaticCollectionKeywordRecognition::Failed(failure);
                    }
                }
                frame.keywords = match recognize_standalone_keyword_list(cursor) {
                    Ok(keywords) => keywords.keywords,
                    Err(failure) => return StaticCollectionKeywordRecognition::Failed(failure),
                };
                StaticCollectionKeywordState::Terminator
            }
            StaticCollectionKeywordState::Terminator => {
                cursor.enter("static.collection-keyword.terminator");
                let inner_period = frame.quoted && cursor.peek() == Some(".");
                if inner_period {
                    if let Err(failure) = cursor.consume(".") {
                        return StaticCollectionKeywordRecognition::Failed(failure);
                    }
                }
                if frame.quoted {
                    if let Err(failure) = cursor.consume("\"") {
                        return StaticCollectionKeywordRecognition::Failed(failure);
                    }
                }
                if !inner_period || cursor.peek() == Some(".") {
                    if let Err(failure) = cursor.consume(".") {
                        cursor.rollback(checkpoint);
                        return StaticCollectionKeywordRecognition::UnsupportedEnvelope(failure);
                    }
                }
                StaticCollectionKeywordState::Annotation
            }
            StaticCollectionKeywordState::Annotation => {
                cursor.enter("static.collection-keyword.annotation");
                let Some(objects) = frame.objects.as_ref() else {
                    return StaticCollectionKeywordRecognition::Failed(
                        cursor.fail("a bound collection for the reminder"),
                    );
                };
                if let Err(failure) = recognize_keyword_atom_reminder_annotation(
                    cursor,
                    &frame.keywords,
                    &objects.predicate,
                ) {
                    return StaticCollectionKeywordRecognition::Failed(failure);
                }
                StaticCollectionKeywordState::Complete
            }
            StaticCollectionKeywordState::Complete => {
                cursor.enter("static.collection-keyword.complete");
                if let Err(failure) = cursor.finish() {
                    cursor.rollback(checkpoint);
                    return StaticCollectionKeywordRecognition::UnsupportedEnvelope(failure);
                }
                let Some(objects) = frame.objects else {
                    return StaticCollectionKeywordRecognition::Failed(
                        cursor.fail("a populated collection subject"),
                    );
                };
                return StaticCollectionKeywordRecognition::Parsed(
                    StaticCollectionKeywordGrantNode {
                        objects,
                        keywords: frame.keywords,
                        exclude_source: frame.exclude_source,
                    },
                );
            }
        };
    }
}

// ---------------------------------------------------------------------------
// Static abilities of a card population outside the battlefield.

/// What a static ability says about the cards of a population (CR 113.6:
/// the abilities a card has in the zone it is in; CR 115.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PopulationStaticPredicateNode {
    /// `has|have KEYWORD`: each card of the population has the keyword's
    /// abilities while it is there.
    Keyword(PopulationKeywordNode),
    /// `can't be the target(s) of SOURCES`, read by the shared targeting
    /// prohibition child with its source branches and controllers.
    Untargetable(TargetingProhibitionNode),
}

/// `[During your turn,] POPULATION has|have KEYWORD.` (with the cost
/// amendment and the keyword's reminder) or `POPULATION can't be the targets
/// of spells or abilities.`: one persistent statement about a card
/// population. The population is the shared card population child; the
/// keyword is the shared keyword pipeline's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct StaticCardPopulationNode {
    /// `During your turn,` (CR 611.3a): the statement holds while the
    /// ability's controller is the active player.
    pub during_controller_turn: bool,
    /// `PERMANENTS on the battlefield and POPULATION can't be the targets
    /// ...`: a battlefield member coordinated before the card population
    /// (CR 115.4). The same targeting prohibition applies to both; only an
    /// untargetable statement admits it.
    pub permanents: Option<ObjectQueryNode>,
    pub cards: CardPopulationNode,
    pub predicate: PopulationStaticPredicateNode,
}

pub(in crate::oracle::canonical) enum StaticCardPopulationRecognition {
    Parsed(StaticCardPopulationNode),
    NotClaimed,
    Failed(MachineFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopulationStaticState {
    Condition,
    Cards,
    Predicate,
    Keyword,
    Terminator,
    Amendment,
    Reminder,
    Complete,
}

/// The type line the population's keyword is compiled for: the card type
/// its query names when it names exactly one (`instant and sorcery cards`
/// cast as spells, `land cards`), a creature otherwise.
fn population_type_line(predicate: &ObjectPredicate) -> &'static str {
    fn names(predicate: &ObjectPredicate, card_type: ObjectCardType) -> bool {
        match predicate {
            ObjectPredicate::CardType(named) => *named == card_type,
            ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
                operands.iter().any(|operand| names(operand, card_type))
            }
            _ => false,
        }
    }
    if names(predicate, ObjectCardType::Instant) || names(predicate, ObjectCardType::Sorcery) {
        "Instant"
    } else if names(predicate, ObjectCardType::Land) {
        "Land"
    } else if names(predicate, ObjectCardType::Enchantment)
        && !names(predicate, ObjectCardType::Creature)
    {
        "Enchantment"
    } else if names(predicate, ObjectCardType::Artifact)
        && !names(predicate, ObjectCardType::Creature)
    {
        "Artifact"
    } else {
        "Creature"
    }
}

/// Whether `on the battlefield and` follows within the subject, before its
/// predicate (`can't`, `has`, `have`) or the sentence's end. Lexical
/// lookahead only: an ordinary population is never re-read.
fn battlefield_member_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (1..12)
        .take_while(|offset| {
            cursor.peek_ahead(*offset).is_some_and(|raw| {
                !matches!(
                    raw.to_ascii_lowercase().as_str(),
                    "." | "can't" | "has" | "have"
                )
            })
        })
        .any(|offset| {
            word(offset, "on")
                && word(offset + 1, "the")
                && word(offset + 2, "battlefield")
                && word(offset + 3, "and")
        })
}

/// Reads one static statement about a card population. Nothing is claimed
/// until a population and its `has|have` or `can't` are read; after that
/// every failure is this frame's.
pub(in crate::oracle::canonical) fn try_recognize_static_card_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> StaticCardPopulationRecognition {
    let checkpoint = cursor.checkpoint();
    let mut state = PopulationStaticState::Condition;
    let mut during_controller_turn = false;
    let mut permanents: Option<ObjectQueryNode> = None;
    let mut cards: Option<CardPopulationNode> = None;
    let mut predicate: Option<PopulationStaticPredicateNode> = None;
    macro_rules! committed {
        ($result:expr) => {
            match $result {
                Ok(value) => value,
                Err(failure) => return StaticCardPopulationRecognition::Failed(failure),
            }
        };
    }
    loop {
        state = match state {
            PopulationStaticState::Condition => {
                cursor.enter("static.card-population.condition");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("during"))
                {
                    if cursor
                        .consume_phrase(&["during", "your", "turn", ","])
                        .is_err()
                    {
                        cursor.rollback(checkpoint);
                        return StaticCardPopulationRecognition::NotClaimed;
                    }
                    during_controller_turn = true;
                }
                PopulationStaticState::Cards
            }
            PopulationStaticState::Cards => {
                // `PERMANENTS on the battlefield and`: the shared collection
                // anchored in the battlefield, coordinated with the card
                // population that follows.
                if battlefield_member_starts(cursor) {
                    permanents = cursor
                        .attempt(|cursor| {
                            cursor.enter("static.card-population.battlefield-member");
                            let objects = recognize_object_collection(cursor)?;
                            cursor.require(
                                objects.denotes_battlefield_permanents() && !objects.exclude_source,
                                "a battlefield collection before `on the battlefield and`",
                            )?;
                            cursor.consume_phrase(&["on", "the", "battlefield", "and"])?;
                            Ok(objects)
                        })
                        .ok();
                }
                cursor.enter("static.card-population.cards");
                match cursor.attempt(recognize_card_population) {
                    Ok(population) => cards = Some(population),
                    Err(_) => {
                        cursor.rollback(checkpoint);
                        return StaticCardPopulationRecognition::NotClaimed;
                    }
                }
                PopulationStaticState::Predicate
            }
            PopulationStaticState::Predicate => {
                cursor.enter("static.card-population.predicate");
                let word = cursor.peek().map(|raw| raw.replace('\u{2019}', "'"));
                match word.as_deref().map(str::to_ascii_lowercase).as_deref() {
                    Some("has" | "have") => {
                        committed!(cursor.require(
                            permanents.is_none(),
                            "a targeting prohibition for a battlefield member and a card population",
                        ));
                        let verb = cursor.peek().unwrap_or("has").to_owned();
                        committed!(cursor.consume(&verb));
                        PopulationStaticState::Keyword
                    }
                    _ if targeting_prohibition_starts(cursor) => {
                        cursor.enter("static.card-population.untargetable");
                        predicate = Some(PopulationStaticPredicateNode::Untargetable(committed!(
                            cursor.attempt(recognize_targeting_prohibition)
                        )));
                        PopulationStaticState::Terminator
                    }
                    _ => {
                        cursor.rollback(checkpoint);
                        return StaticCardPopulationRecognition::NotClaimed;
                    }
                }
            }
            PopulationStaticState::Keyword => {
                let type_line = population_type_line(
                    &cards.as_ref().expect("the population was read").predicate,
                );
                predicate = Some(PopulationStaticPredicateNode::Keyword(committed!(
                    recognize_population_keyword(cursor, type_line)
                )));
                PopulationStaticState::Terminator
            }
            PopulationStaticState::Terminator => {
                cursor.enter("static.card-population.terminator");
                committed!(cursor.consume("."));
                match &predicate {
                    Some(PopulationStaticPredicateNode::Keyword(keyword))
                        if keyword.awaits_cost_amendment() =>
                    {
                        PopulationStaticState::Amendment
                    }
                    Some(PopulationStaticPredicateNode::Keyword(_)) => {
                        PopulationStaticState::Reminder
                    }
                    _ => PopulationStaticState::Complete,
                }
            }
            PopulationStaticState::Amendment => {
                let Some(PopulationStaticPredicateNode::Keyword(keyword)) = predicate.as_mut()
                else {
                    return StaticCardPopulationRecognition::Failed(
                        cursor.fail("a granted cost keyword to amend"),
                    );
                };
                committed!(recognize_population_keyword_cost_amendment(cursor, keyword));
                cursor.enter("static.card-population.amendment.terminator");
                committed!(cursor.consume("."));
                PopulationStaticState::Reminder
            }
            PopulationStaticState::Reminder => {
                if let Some(PopulationStaticPredicateNode::Keyword(keyword)) = predicate.as_ref() {
                    committed!(recognize_population_keyword_reminder(cursor, keyword));
                }
                PopulationStaticState::Complete
            }
            PopulationStaticState::Complete => {
                cursor.enter("static.card-population.complete");
                committed!(cursor.finish());
                return StaticCardPopulationRecognition::Parsed(StaticCardPopulationNode {
                    during_controller_turn,
                    permanents,
                    cards: cards.expect("the population was read"),
                    predicate: predicate.expect("the predicate was read"),
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "static_collection_keyword_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "static_collection_keyword_annotation_tests.rs"]
mod annotation_tests;
