use super::*;
use crate::oracle::syntax::recognize_entities;

#[test]
fn the_unit_reads_every_type_or_one_named_type() {
    for (text, symbol) in [
        ("unspent mana you have", None),
        ("unspent green mana you have", Some("G")),
        ("unspent colorless mana you have", Some("C")),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("unspent-mana-test", &tokens);
        assert!(unspent_mana_count_starts(&cursor), "{text}");
        assert_eq!(
            recognize_unspent_mana_count(&mut cursor).expect(text),
            NumericExpression::Quantity(Box::new(NumericQuantity::UnspentMana { symbol }))
        );
        cursor.finish().expect("the whole unit is consumed");
    }
}

#[test]
fn another_holder_is_an_explicit_failure() {
    let tokens = recognize_entities("unspent mana that player has");
    let mut cursor = OracleTokenCursor::new("unspent-mana-test", &tokens);
    let failure = recognize_unspent_mana_count(&mut cursor).expect_err("only `you have`");
    assert_eq!(failure.state, "numeric.unspent-mana.holder");
}
