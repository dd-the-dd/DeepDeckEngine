use super::*;
use crate::{FixtureStatus, run_fixture_path};
use serde_json::json;
use std::path::PathBuf;

fn draw_rule(count: i64) -> Value {
    json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": count }
        }]
    })
}

/// A parser fixture pinning a one-card draw and a ground-truth reference.
fn scratch(name: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("runtime-rule-from-{name}-{}", std::process::id()));
    fs::create_dir_all(base.join("parser")).expect("scratch directory");
    fs::write(
        base.join("parser/truth.json"),
        json!({ "abilities": [{ "expectedRule": draw_rule(2) }] }).to_string(),
    )
    .unwrap();
    fs::write(
        base.join("parser/cards.json"),
        json!({ "cases": [
            { "id": "draw-one", "expect": { "abilities": [{ "index": 0, "rule": draw_rule(1) }] } },
            { "id": "draw-two", "expect": { "abilities": [{ "index": 0,
                "ruleFrom": { "path": "truth.json", "pointer": "/abilities/0/expectedRule" } }] } },
            { "id": "pointer-only", "expect": { "abilities": [{ "index": 0,
                "ruleAssertions": [{ "pointer": "/kind", "equals": "spellAbility" }] }] } }
        ] })
        .to_string(),
    )
    .unwrap();
    base
}

fn runtime_fixture(rule_source: (&str, Value), expected_hand: usize) -> Value {
    let mut fixture = json!({
        "schemaVersion": "deepdeck-runtime-fixture/v1",
        "id": "rule-from-draw",
        "initialState": {
            "activePlayerId": "player-0",
            "players": [
                {
                    "id": "player-0",
                    "name": "Pilot",
                    "library": [
                        { "id": "draw-a", "name": "Draw A", "typeLine": "Land" },
                        { "id": "draw-b", "name": "Draw B", "typeLine": "Land" }
                    ],
                    "hand": [{ "id": "fixture-source", "name": "Fixture Source", "typeLine": "Sorcery", "manaCost": "{0}" }]
                },
                { "id": "player-1", "name": "Opponent" }
            ]
        },
        "actions": [
            { "kind": "castSpell", "controllerId": "player-0", "sourceDefinitionId": "fixture-source" },
            { "kind": "resolveTopStack" }
        ],
        "assertions": [{ "kind": "zoneCount", "playerId": "player-0", "zone": "hand", "equals": expected_hand }]
    });
    fixture[rule_source.0] = rule_source.1;
    fixture
}

fn reference(case: &str, ability: u64) -> (&'static str, Value) {
    (
        "ruleFrom",
        json!({ "parserFixture": "parser/cards.json", "case": case, "ability": ability }),
    )
}

fn run(base: &Path, name: &str, fixture: Value) -> crate::FixtureResult {
    let path = base.join(format!("{name}.json"));
    fs::write(&path, fixture.to_string()).unwrap();
    run_fixture_path(&path)
}

#[test]
fn rule_from_executes_the_parser_fixture_exact_rule() {
    let base = scratch("exact");
    let result = run(&base, "one", runtime_fixture(reference("draw-one", 0), 1));
    assert!(
        matches!(result.status, FixtureStatus::Passed),
        "{:?}",
        result.error
    );
    // Same rule, deliberately wrong outcome: the reference really drives the game.
    let result = run(&base, "wrong", runtime_fixture(reference("draw-one", 0), 2));
    assert!(matches!(result.status, FixtureStatus::Failed));
    // A ground-truth reference inside the parser fixture is followed.
    let result = run(&base, "two", runtime_fixture(reference("draw-two", 0), 2));
    assert!(
        matches!(result.status, FixtureStatus::Passed),
        "{:?}",
        result.error
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn rule_from_rejects_missing_or_ambiguous_references() {
    let base = scratch("invalid");
    for (name, fixture, message) in [
        (
            "missing-case",
            runtime_fixture(reference("no-such-case", 0), 1),
            "has no case",
        ),
        (
            "missing-ability",
            runtime_fixture(reference("draw-one", 3), 1),
            "no expectation for ability 3",
        ),
        (
            "pointer-only",
            runtime_fixture(reference("pointer-only", 0), 1),
            "pins no exact rule",
        ),
        (
            "missing-file",
            runtime_fixture(
                (
                    "ruleFrom",
                    json!({ "parserFixture": "parser/none.json", "case": "draw-one", "ability": 0 }),
                ),
                1,
            ),
            "cannot read",
        ),
        (
            "unknown-field",
            runtime_fixture(
                (
                    "ruleFrom",
                    json!({ "parserFixture": "parser/cards.json", "case": "draw-one", "ability": 0, "mode": "x" }),
                ),
                1,
            ),
            "unknown field",
        ),
    ] {
        let result = run(&base, name, fixture);
        assert!(matches!(result.status, FixtureStatus::Failed), "{name}");
        let error = result.error.unwrap_or_default();
        assert!(error.contains(message), "{name}: {error}");
    }
    let mut both = runtime_fixture(reference("draw-one", 0), 1);
    both["rule"] = draw_rule(1);
    let result = run(&base, "both", both);
    assert!(result.error.unwrap_or_default().contains("not both"));
    let _ = fs::remove_dir_all(&base);
}
