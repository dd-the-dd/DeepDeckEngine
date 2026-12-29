use super::*;
use crate::oracle::syntax::recognize_entities;

fn read(text: &str) -> MachineResult<RemainingCastsNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("remaining-casts", &tokens);
    assert!(remaining_casts_predicate_starts(&cursor), "{text}");
    recognize_remaining_casts_predicate(&mut cursor)
}

#[test]
fn a_remaining_cast_quota_reads_its_number_and_spell_set() {
    for (text, maximum) in [
        ("can cast only one more spell this turn.", 1),
        ("can cast only two additional spells this turn.", 2),
        ("can cast only one more creature spell this turn.", 1),
    ] {
        let node = read(text).unwrap_or_else(|failure| panic!("{text}: {failure:?}"));
        assert_eq!(node.maximum, maximum, "{text}");
        assert!(node.spells.caster.is_none(), "{text}");
    }
}

/// Without `more` the count has no origin: it is another rule.
#[test]
fn a_quota_without_an_origin_is_refused() {
    let failure = read("can cast only one spell this turn.").expect_err("no origin");
    assert_eq!(failure.state, "temporary-rule.remaining-casts.origin");
}
