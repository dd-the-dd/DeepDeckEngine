//! Self-tests of the assertion vocabulary: each assertion kind passes on the
//! parser's real output and a deliberately wrong expectation fails.

use super::*;
use serde_json::json;

const MANA_SOURCE: &str = "{T}: Add {G}.";
const UNKNOWN_WORD: &str = "Frobnicate the moon.";

fn request(oracle_text: &str) -> Value {
    json!({
        "cardName": "Fixture Mana Source",
        "typeLine": "Land",
        "manaCost": null,
        "oracleText": oracle_text,
        "layout": null,
        "faces": []
    })
}

fn case_fixture(oracle_text: &str, expect: Value) -> ParserFixture {
    serde_json::from_value(json!({
        "schemaVersion": FIXTURE_SCHEMA_VERSION,
        "id": "vocabulary/self-test",
        "cases": [{ "id": "case", "request": request(oracle_text), "expect": expect }]
    }))
    .expect("self-test fixture deserializes")
}

/// Validates, resolves and evaluates the single case like the runner does.
fn evaluate_in(base: &Path, oracle_text: &str, expect: Value) -> Result<(), String> {
    let mut fixture = case_fixture(oracle_text, expect);
    validate_fixture(&fixture, &mut HashSet::new())?;
    resolve_rule_references(&mut fixture, base)?;
    let case = &fixture.cases[0];
    let parsed = parse_oracle_card(case.request.clone().into());
    evaluate_case(&parsed, &case.expect)
}

fn evaluate(oracle_text: &str, expect: Value) -> Result<(), String> {
    evaluate_in(Path::new("."), oracle_text, expect)
}

fn mana_success(ability: Value) -> Value {
    json!({ "outcome": "success", "cardStatus": "canonical", "abilityCount": 1, "abilities": [ability] })
}

fn mana_rule() -> Value {
    parse_oracle_card(
        serde_json::from_value::<FixtureParseRequest>(request(MANA_SOURCE))
            .unwrap()
            .into(),
    )
    .abilities[0]
        .rule
        .clone()
        .expect("the mana source parses to a rule")
}

#[test]
fn no_unknown_tokens_passes_on_known_words_and_fails_on_an_unknown_word() {
    evaluate(
        MANA_SOURCE,
        mana_success(json!({ "index": 0, "noUnknownTokens": true })),
    )
    .expect("every token of the mana ability is known");
    evaluate(
        MANA_SOURCE,
        json!({ "outcome": "success", "cardStatus": "canonical", "noUnknownTokens": true }),
    )
    .expect("card-level flag checks every ability");

    let parsed = parse_oracle_card(
        serde_json::from_value::<FixtureParseRequest>(request(UNKNOWN_WORD))
            .unwrap()
            .into(),
    );
    assert!(
        parsed.abilities[0]
            .entities
            .iter()
            .any(|entity| entity.token_type == "unknown"),
        "the self-test needs an unknown word"
    );
    let wrong = json!({
        "outcome": "failure",
        "cardStatus": parsed.status,
        "noUnknownTokens": true,
        "diagnostics": [{ "abilityIndex": 0, "code": parsed.abilities[0].diagnostics[0].code }]
    });
    let error = evaluate(UNKNOWN_WORD, wrong).expect_err("an unknown word must fail the flag");
    assert!(error.contains("unknown tokens"), "{error}");
}

#[test]
fn absent_pointer_passes_on_a_missing_field_and_fails_on_a_present_one() {
    evaluate(
        MANA_SOURCE,
        mana_success(json!({ "index": 0, "ruleAssertions": [{ "pointer": "/noSuchField", "absent": true }] })),
    )
    .expect("a missing field is absent");
    let error = evaluate(
        MANA_SOURCE,
        mana_success(json!({ "index": 0, "ruleAssertions": [{ "pointer": "/effects/0/kind", "absent": true }] })),
    )
    .expect_err("a present field must fail");
    assert!(error.contains("must be absent"), "{error}");
}

#[test]
fn rule_does_not_contain_passes_on_a_foreign_name_and_fails_on_an_emitted_kind() {
    evaluate(
        MANA_SOURCE,
        mana_success(json!({ "index": 0, "ruleAssertions": [
            { "pointer": "", "notContains": "resolveSpellInstruction" },
            { "pointer": "/effects/0", "contains": "addMana" }
        ] })),
    )
    .expect("the rule names addMana and no card-specific operation");
    let error = evaluate(
        MANA_SOURCE,
        mana_success(
            json!({ "index": 0, "ruleAssertions": [{ "pointer": "", "notContains": "addMana" }] }),
        ),
    )
    .expect_err("an emitted kind must fail notContains");
    assert!(error.contains("must not contain"), "{error}");
    let error = evaluate(
        MANA_SOURCE,
        mana_success(
            json!({ "index": 0, "ruleAssertions": [{ "pointer": "", "contains": "drawCards" }] }),
        ),
    )
    .expect_err("a missing kind must fail contains");
    assert!(error.contains("must contain"), "{error}");
}

#[test]
fn explicit_null_equality_is_distinct_from_an_omitted_operator() {
    let fixture = case_fixture(
        MANA_SOURCE,
        mana_success(
            json!({ "index": 0, "ruleAssertions": [{ "pointer": "/kind", "equals": null }] }),
        ),
    );
    validate_fixture(&fixture, &mut HashSet::new()).expect("equals null is one operator");
    let error = evaluate(
        MANA_SOURCE,
        mana_success(
            json!({ "index": 0, "ruleAssertions": [{ "pointer": "/kind", "equals": null }] }),
        ),
    )
    .expect_err("the kind is not null");
    assert!(error.contains("mismatch"), "{error}");

    for assertion in [
        json!({ "pointer": "/kind" }),
        json!({ "pointer": "/kind", "equals": "manaAbility", "absent": true }),
        json!({ "pointer": "kind", "equals": "manaAbility" }),
    ] {
        let fixture = case_fixture(
            MANA_SOURCE,
            mana_success(json!({ "index": 0, "ruleAssertions": [assertion] })),
        );
        assert!(validate_fixture(&fixture, &mut HashSet::new()).is_err());
    }
}

#[test]
fn result_assertions_read_the_whole_parse_result() {
    evaluate(
        MANA_SOURCE,
        json!({ "outcome": "success", "cardStatus": "canonical", "resultAssertions": [
            { "pointer": "/abilities/0/source/text", "equals": MANA_SOURCE },
            { "pointer": "/abilities/0/source/faceId", "absent": true }
        ] }),
    )
    .expect("the ability source is the printed line");
    let error = evaluate(
        MANA_SOURCE,
        json!({ "outcome": "success", "cardStatus": "canonical", "resultAssertions": [
            { "pointer": "/abilities/0/source/text", "equals": "{T}: Add {U}." }
        ] }),
    )
    .expect_err("a different source text must fail");
    assert!(error.contains("parse result pointer"), "{error}");
}

#[test]
fn rule_from_reads_the_reviewed_ground_truth_and_fails_on_a_different_rule() {
    let base =
        std::env::temp_dir().join(format!("parser-fixture-rule-from-{}", std::process::id()));
    fs::create_dir_all(&base).expect("temporary directory");
    let truth = base.join("truth.json");
    fs::write(
        &truth,
        serde_json::to_string(&json!({ "abilities": [
            { "expectedRule": mana_rule() },
            { "expectedRule": { "kind": "manaAbility", "effects": [] } }
        ] }))
        .unwrap(),
    )
    .expect("ground truth written");
    let reference = |pointer: &str| {
        mana_success(
            json!({ "index": 0, "ruleFrom": { "path": "truth.json", "pointer": pointer } }),
        )
    };

    evaluate_in(&base, MANA_SOURCE, reference("/abilities/0/expectedRule"))
        .expect("the parser emits the reviewed rule");
    let error = evaluate_in(&base, MANA_SOURCE, reference("/abilities/1/expectedRule"))
        .expect_err("a different reviewed rule must fail");
    assert!(error.contains("rule mismatch"), "{error}");
    let error = evaluate_in(&base, MANA_SOURCE, reference("/abilities/2/expectedRule"))
        .expect_err("a missing pointer must fail");
    assert!(error.contains("has no JSON pointer"), "{error}");
    let error = evaluate_in(
        &base,
        MANA_SOURCE,
        mana_success(json!({ "index": 0, "rule": mana_rule(),
            "ruleFrom": { "path": "truth.json", "pointer": "/abilities/0/expectedRule" } })),
    )
    .expect_err("rule and ruleFrom are exclusive");
    assert!(error.contains("not both"), "{error}");
    let _ = fs::remove_dir_all(&base);
}
