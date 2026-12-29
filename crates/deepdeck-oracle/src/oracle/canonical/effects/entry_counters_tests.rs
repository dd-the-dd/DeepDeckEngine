use super::*;
use crate::oracle::model::AbilitySource;
use crate::oracle::syntax::{AbilityInput, recognize_oracle_entities, resolve_counter_name_spans};

fn parse(type_line: &str, text: &str) -> MachineResult<CanonicalRuleDraft> {
    let source = AbilitySource {
        face_id: None,
        text: text.to_string(),
        line_start: 0,
        line_end: text.len(),
    };
    let mut tokens = recognize_oracle_entities(text);
    resolve_counter_name_spans(&mut tokens);
    let input = AbilityInput {
        face_name: "Test Card",
        face_type_line: type_line,
        source: &source,
        tokens: &tokens,
        name_links: &[],
        name_resolution_failure: None,
    };
    assert!(claims_promoted_source_entry_counters_family(&input));
    parse_promoted_source_entry_counters(&input)
}

fn replacement(draft: &CanonicalRuleDraft) -> &Value {
    assert_eq!(draft.rule["event"]["kind"], "wouldEnterBattlefield");
    &draft.rule["replacement"][0]
}

#[test]
fn article_quantity_places_one_plus_counter() {
    let draft = parse(
        "Creature - Rat",
        "This creature enters with a +1/+1 counter on it.",
    )
    .expect("entry counter");
    let op = replacement(&draft);
    assert_eq!(op["kind"], "putEnteringCounters");
    assert_eq!(op["counter"], "+1/+1");
    assert_eq!(op["count"], json!({"kind":"integer","value":1}));
}

#[test]
fn literal_negative_counters_on_a_creature() {
    // Table-driven: one row per former value-only duplicate test.
    for (_case, v0, v1, v2, v3) in [
        (
            "literal_negative_counters_on_a_creature",
            "Creature - Elemental",
            "This creature enters with two -1/-1 counters on it.",
            "-1/-1",
            2,
        ),
        (
            "named_counter_on_a_non_creature_source",
            "Artifact",
            "This artifact enters with three film counters on it.",
            "film",
            3,
        ),
    ] {
        let draft = parse(v0, v1).expect("entry counter");
        assert_eq!(replacement(&draft)["counter"], v2);
        assert_eq!(
            replacement(&draft)["count"],
            json!({"kind":"integer","value":v3})
        );
    }
}

#[test]
fn variable_quantity_reads_the_declared_x() {
    let draft = parse(
        "Creature - Hydra",
        "This creature enters with X +1/+1 counters on it.",
    )
    .expect("entry counter");
    assert_eq!(
        replacement(&draft)["count"],
        json!({"kind": "decisionResult", "decisionId": "xValue"})
    );
}

#[test]
fn for_each_scales_the_article_quantity_with_a_shared_count() {
    let draft = parse(
        "Creature - Human",
        "This creature enters with a +1/+1 counter on it for each other creature you control.",
    )
    .expect("entry counter");
    let count = &replacement(&draft)["count"];
    assert_eq!(count["kind"], "countPermanents");
    assert_eq!(count["excludeSource"], true);
}

#[test]
fn for_each_multiplies_a_literal_quantity_and_names_the_counter() {
    let draft = parse(
        "Artifact",
        "This artifact enters with two charge counters on it for each land you control.",
    )
    .expect("entry counter");
    let count = &replacement(&draft)["count"];
    assert_eq!(count["kind"], "multiply");
    assert_eq!(count["left"], json!({"kind":"integer","value":2}));
    assert_eq!(replacement(&draft)["counter"], "charge");
}

/// Dakkon / Centaur Vinecrasher: the deferred `a number of` quantity is
/// stated after the recipient and is the same shared count a `for each`
/// scale reads, never a guessed literal.
#[test]
fn deferred_quantity_is_the_postposed_equal_to_amount() {
    let deferred = parse(
        "Creature - Construct",
        "This creature enters with a number of +1/+1 counters on it equal to the number of lands you control.",
    )
    .expect("a deferred entry quantity");
    let scaled = parse(
        "Artifact",
        "This artifact enters with two charge counters on it for each land you control.",
    )
    .expect("entry counter");
    assert_eq!(replacement(&deferred)["counter"], "+1/+1");
    assert_eq!(
        replacement(&deferred)["count"],
        replacement(&scaled)["count"]["right"]
    );
}

#[test]
fn near_miss_deferred_quantity_without_equal_to_fails_at_its_closer() {
    let failure = parse(
        "Creature - Construct",
        "This creature enters with a number of +1/+1 counters on it.",
    )
    .expect_err("`a number of` states no amount without `equal to`");
    assert!(
        failure
            .to_string()
            .contains("numeric.postposed-amount.equal-to"),
        "{failure}"
    );
}

/// Rigging Runner: the trailing condition is kept on the replacement and
/// checked as the permanent enters (CR 614.1c), never dropped.
#[test]
fn trailing_condition_gates_the_entry_replacement() {
    let draft = parse(
        "Creature - Human",
        "This creature enters with a +1/+1 counter on it if you attacked this turn.",
    )
    .expect("conditional entry counter");
    assert_eq!(replacement(&draft)["kind"], "putEnteringCounters");
    assert_eq!(draft.rule["condition"]["kind"], "compare");
    assert_eq!(
        draft.rule["condition"]["left"]["event"], "attackerDeclared",
        "{}",
        draft.rule
    );
}

#[test]
fn near_miss_unsupported_trailing_condition_is_not_dropped() {
    // The cast-from-hand record is a shared condition atom (CR 601.2a).
    let draft = parse(
        "Creature - Human",
        "This creature enters with a +1/+1 counter on it if you cast it from your hand.",
    )
    .expect("a cast-record entry condition");
    assert_eq!(draft.rule["condition"]["kind"], "wasCastFromHand");
    // Near miss: a cast zone the record does not name stays explicit.
    let failure = parse(
        "Creature - Human",
        "This creature enters with a +1/+1 counter on it if you cast it from your graveyard.",
    )
    .expect_err("an unread condition has no entry-counter representation");
    assert!(failure.to_string().contains("condition"), "{failure}");
}

#[test]
fn near_miss_noncreature_literal_zero_is_rejected() {
    assert!(
        parse(
            "Artifact",
            "This artifact enters with 0 charge counters on it."
        )
        .is_err()
    );
}

/// CR 702.138c: the source's own escape record selects one of the two
/// placements; both are parts of one replacement.
#[test]
fn an_escaped_source_enters_with_the_other_placement() {
    let draft = parse(
        "Legendary Creature - Zombie Hydra",
        "This creature enters with six +1/+1 counters on it. It escapes with twelve +1/+1 counters on it instead.",
    )
    .expect("two placements of one entry replacement");
    let op = replacement(&draft);
    assert_eq!(op["kind"], "conditional");
    assert_eq!(op["condition"]["kind"], "castChoiceMade");
    assert_eq!(op["condition"]["choice"], "escape");
    assert_eq!(op["then"][0]["count"], json!({"kind":"integer","value":12}));
    assert_eq!(op["else"][0]["count"], json!({"kind":"integer","value":6}));
    for branch in ["then", "else"] {
        assert_eq!(op[branch][0]["kind"], "putEnteringCounters");
        assert_eq!(op[branch][0]["counter"], "+1/+1");
    }
}

#[test]
fn an_escape_placement_without_instead_is_not_read() {
    assert!(
        parse(
            "Creature - Hydra",
            "This creature enters with six +1/+1 counters on it. It escapes with twelve +1/+1 counters on it.",
        )
        .is_err()
    );
}
