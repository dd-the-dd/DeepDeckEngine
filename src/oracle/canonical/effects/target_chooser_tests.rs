use super::*;

#[test]
fn each_chooser_lowers_to_its_own_typed_value_and_the_controller_to_none() {
    assert_eq!(lower_target_chooser(TargetChooser::Controller), None);
    assert_eq!(
        lower_target_chooser(TargetChooser::AtRandom),
        Some(json!({ "kind": "random" }))
    );
    assert_eq!(
        lower_target_chooser(TargetChooser::DelegatedTo(TargetChooserPlayer::AnOpponent)),
        Some(json!({ "kind": "anOpponent" }))
    );
    assert_eq!(
        lower_target_chooser(TargetChooser::DelegatedTo(TargetChooserPlayer::EventPlayer)),
        Some(json!({ "kind": "triggeringPlayer" }))
    );
}

/// The shared declaration builder moves the chooser the slot's candidate
/// lowering carried; candidates never keep it.
#[test]
fn the_declaration_builder_hoists_the_slot_chooser_out_of_its_candidates() {
    let decision = target_decision(
        "targetPermanent",
        json!({ "kind": "permanents", "chooser": { "kind": "random" } }),
        1,
        1,
    );
    assert_eq!(decision["chooser"], json!({ "kind": "random" }));
    assert!(decision["candidates"].get("chooser").is_none());
    let plain = target_decision("targetPermanent", json!({ "kind": "permanents" }), 1, 1);
    assert!(plain.get("chooser").is_none());
}

/// A parsed node shape whose slots render their `chooser` field like the
/// real target slots the guard scans.
#[derive(Debug)]
#[allow(dead_code)]
struct ParsedSlot {
    chooser: TargetChooser,
}

#[derive(Debug)]
#[allow(dead_code)]
struct ParsedSlots {
    first: ParsedSlot,
    second: ParsedSlot,
}

/// A delegated slot whose declaration lost its chooser is refused instead
/// of being declared by the controller; the controller's own slots need no
/// declaration proof.
#[test]
fn a_dropped_chooser_fails_the_sequence_lowering() {
    let tokens = crate::oracle::syntax::recognize_entities("Destroy target creature.");
    let parsed = ParsedSlots {
        first: ParsedSlot {
            chooser: TargetChooser::AtRandom,
        },
        second: ParsedSlot {
            chooser: TargetChooser::Controller,
        },
    };
    let carried = [json!({ "kind": "chooseTargets", "chooser": { "kind": "random" } })];
    let dropped = [json!({ "kind": "chooseTargets" })];
    let mut cursor = OracleTokenCursor::new("test.target-chooser", &tokens);
    assert!(require_lowered_target_choosers(&mut cursor, &parsed, &carried).is_ok());
    let failure = require_lowered_target_choosers(&mut cursor, &parsed, &dropped)
        .expect_err("the random slot has no declaration carrying it");
    assert_eq!(failure.state, "lower.target-chooser.declaration");
    let controller_only = ParsedSlots {
        first: ParsedSlot {
            chooser: TargetChooser::Controller,
        },
        second: ParsedSlot {
            chooser: TargetChooser::Controller,
        },
    };
    assert!(require_lowered_target_choosers(&mut cursor, &controller_only, &dropped).is_ok());
}
