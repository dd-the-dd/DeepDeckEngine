use crate::oracle::syntax::recognize_entities;

use super::super::super::super::OracleTokenCursor;
use super::super::super::{LocalPlayerReference, NumericAtom, NumericExpression};
use super::super::PlayerModifierNode;
use super::recognize_static_additional_land_play;

fn recognize(text: &str) -> super::super::super::super::MachineResult<PlayerModifierNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("additional-land-play-test", &tokens);
    recognize_static_additional_land_play(&mut cursor)
}

#[test]
fn controller_one_land_modifier_is_typed_and_consumed_completely() {
    // Table-driven: one row per former value-only duplicate test.
    for (_case, v0, v1, v2) in [
        (
            "controller_one_land_modifier_is_typed_and_consumed_completely",
            "You may play an additional land on each of your turns.",
            "canonical modifier parses",
            1,
        ),
        (
            "numeric_sibling_reuses_the_shared_expression_child",
            "You may play two additional lands on each of your turns.",
            "plural numeric sibling parses",
            2,
        ),
    ] {
        assert_eq!(
            recognize(v0).expect(v1),
            PlayerModifierNode::AdditionalLandPlay {
                player: LocalPlayerReference::Controller,
                count: NumericExpression::Atom(NumericAtom::Integer(v2)),
            }
        );
    }
}

#[test]
fn temporary_duration_does_not_become_a_static_permission() {
    // Table-driven: one row per former value-only duplicate test.
    for (_case, v0, v1, v2, v3, v4) in [
        (
            "temporary_duration_does_not_become_a_static_permission",
            "You may play an additional land this turn.",
            "temporary permission requires a different parent",
            "modifier.additional-land-play.period.on",
            "this",
            "on",
        ),
        (
            "singular_plural_disagreement_is_a_structured_failure",
            "You may play two additional land on each of your turns.",
            "two requires the plural land noun",
            "modifier.additional-land-play.land",
            "land",
            "lands",
        ),
    ] {
        let failure = recognize(v0).expect_err(v1);

        assert_eq!(failure.state, v2);
        assert_eq!(failure.actual.as_deref(), Some(v3));
        assert_eq!(failure.expected, v4);
    }
}

#[test]
fn another_player_is_not_approximated_as_the_controller() {
    let failure = recognize("Each player may play an additional land on each of their turns.")
        .expect_err("shared-player permission needs a distinct player-set parent");

    assert_eq!(failure.state, "reference.anaphora.start");
    assert_eq!(failure.actual.as_deref(), Some("Each"));
}
