use super::class_level_header_from_tokens;
use crate::oracle::syntax::recognize_entities;

fn recognize(text: &str) -> Option<i64> {
    let tokens = recognize_entities(text);
    class_level_header_from_tokens(&tokens)
}

#[test]
fn class_level_header_consumes_mana_colon_level_and_integer() {
    assert_eq!(recognize("{1}{B}: Level 2"), Some(2));
    assert_eq!(recognize("{3}{G}{G}: LEVEL 12"), Some(12));
}

#[test]
fn class_level_header_rejects_levels_below_two_and_non_integer_values() {
    // Table-driven: one row per former value-only duplicate test.
    for (_case, v0, v1) in [
        (
            "class_level_header_rejects_levels_below_two_and_non_integer_values",
            "{1}{B}: Level 1",
            "{1}{B}: Level X",
        ),
        (
            "class_level_header_requires_complete_token_consumption",
            "{1}{B}: Level 2 now",
            "{1}{B}: Level 2.",
        ),
    ] {
        assert_eq!(recognize(v0), None);
        assert_eq!(recognize(v1), None);
    }
}
