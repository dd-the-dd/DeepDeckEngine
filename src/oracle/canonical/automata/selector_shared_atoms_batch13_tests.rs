//! The card phrase's prenominal members (negated types, headed alternatives,
//! `and/or` lists), the player-relation tense slot and the source-bound
//! comparison admission of the shared object query.
use crate::oracle::canonical::OracleTokenCursor;
use crate::oracle::syntax::recognize_entities;

use super::{
    CardSupertype, ComparisonRhsAdmission, ObjectCardType, ObjectPredicate, ObjectQueryContext,
    recognize_object_noun_query, recognize_recorded_object_query, recognize_search_card_selector,
};

fn card_phrase(text: &str, plural: bool) -> Result<ObjectPredicate, String> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("search-card-members-test", &tokens);
    let predicate = recognize_search_card_selector(&mut cursor, plural)
        .map_err(|failure| failure.state.to_string())?;
    cursor
        .finish()
        .map_err(|failure| failure.state.to_string())?;
    Ok(predicate)
}

fn not(predicate: ObjectPredicate) -> ObjectPredicate {
    ObjectPredicate::Not(Box::new(predicate))
}

#[test]
fn negated_type_supertype_and_subtype_prefixes_modify_the_card_noun() {
    let cases = [
        (
            "nonland card",
            not(ObjectPredicate::CardType(ObjectCardType::Land)),
        ),
        (
            "noncreature artifact card",
            ObjectPredicate::Intersection(vec![
                not(ObjectPredicate::CardType(ObjectCardType::Creature)),
                ObjectPredicate::CardType(ObjectCardType::Artifact),
            ]),
        ),
        (
            "nonbasic land card",
            ObjectPredicate::Intersection(vec![
                not(ObjectPredicate::Supertype(CardSupertype::Basic)),
                ObjectPredicate::CardType(ObjectCardType::Land),
            ]),
        ),
        (
            "non-Human creature card",
            ObjectPredicate::Intersection(vec![
                not(ObjectPredicate::Subtype("Human".to_string())),
                ObjectPredicate::CardType(ObjectCardType::Creature),
            ]),
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(card_phrase(text, false), Ok(expected), "{text}");
    }
}

#[test]
fn headed_prenominal_groups_share_one_card_noun() {
    assert_eq!(
        card_phrase("Bird or basic land card", false),
        Ok(ObjectPredicate::Union(vec![
            ObjectPredicate::Subtype("Bird".to_string()),
            ObjectPredicate::Intersection(vec![
                ObjectPredicate::Supertype(CardSupertype::Basic),
                ObjectPredicate::CardType(ObjectCardType::Land),
            ]),
        ]))
    );
    assert_eq!(
        card_phrase("artifact or Dragon card", false),
        Ok(ObjectPredicate::Union(vec![
            ObjectPredicate::CardType(ObjectCardType::Artifact),
            ObjectPredicate::Subtype("Dragon".to_string()),
        ]))
    );
    assert_eq!(
        card_phrase("Faerie or instant card", false),
        Ok(ObjectPredicate::Union(vec![
            ObjectPredicate::Subtype("Faerie".to_string()),
            ObjectPredicate::CardType(ObjectCardType::Instant),
        ]))
    );
}

#[test]
fn and_or_closes_a_card_type_or_subtype_list() {
    assert_eq!(
        card_phrase("artifact, creature, and/or enchantment cards", true),
        Ok(ObjectPredicate::Union(vec![
            ObjectPredicate::CardType(ObjectCardType::Artifact),
            ObjectPredicate::CardType(ObjectCardType::Creature),
            ObjectPredicate::CardType(ObjectCardType::Enchantment),
        ]))
    );
    assert_eq!(
        card_phrase("Dragon and/or Lesson cards", true),
        Ok(ObjectPredicate::Union(vec![
            ObjectPredicate::Subtype("Dragon".to_string()),
            ObjectPredicate::Subtype("Lesson".to_string()),
        ]))
    );
}

#[test]
fn an_adjective_list_without_a_head_is_not_a_prenominal_union() {
    // `basic, Sphere, or Locus land card` distributes its adjectives over the
    // land noun; reading `basic` alone as a union member would widen it.
    assert_eq!(
        card_phrase("basic, Sphere, or Locus land card", false),
        Err("selector.search-card.card-noun".to_string())
    );
}

#[test]
fn a_past_tense_control_relation_is_read_only_by_a_record_consumer() {
    let tokens = recognize_entities("a permanent you controlled");
    let mut cursor = OracleTokenCursor::new("recorded-query-test", &tokens);
    // `a` is the parent's quantity; the record consumer reads the noun phrase.
    cursor.consume("a").expect("article");
    let recorded = recognize_recorded_object_query(&mut cursor).expect("recorded query");
    assert!(recorded.controller.is_some());

    let mut cursor = OracleTokenCursor::new("present-query-test", &tokens);
    cursor.consume("a").expect("article");
    let query = recognize_object_noun_query(&mut cursor, ObjectQueryContext::ORDINARY)
        .expect("the noun phrase reads its relation");
    let failure = query
        .into_object_query(&mut cursor)
        .expect_err("a present-object projection refuses the past tense");
    assert_eq!(
        failure.state,
        "selector.controller-qualifier.relation-or-negation"
    );
    assert_eq!(failure.actual.as_deref(), Some("controlled"));
}

#[test]
fn both_relations_must_share_one_tense() {
    let tokens = recognize_entities("permanent you both own and controlled");
    let mut cursor = OracleTokenCursor::new("both-relations-test", &tokens);
    let failure = recognize_object_noun_query(&mut cursor, ObjectQueryContext::ORDINARY)
        .expect_err("a tense mismatch is refused");
    assert_eq!(failure.state, "selector.player-relation.both.tense");
}

#[test]
fn the_source_bound_admission_reads_source_counters_but_not_bound_objects() {
    let counters = super::super::NumericExpression::CountCounters {
        object: super::super::LocalObjectReference::SourceSelf,
        counter: crate::oracle::counter_name::CounterName::from_parts(["charge"])
            .expect("counter name"),
    };
    assert!(ComparisonRhsAdmission::SourceBound.admits(&counters));
    assert!(!ComparisonRhsAdmission::Literal.admits(&counters));
    let spell_value = super::super::NumericExpression::EventValue(
        super::super::EventNumericBinding::CastSpellManaValue,
    );
    assert!(!ComparisonRhsAdmission::SourceBound.admits(&spell_value));
}
