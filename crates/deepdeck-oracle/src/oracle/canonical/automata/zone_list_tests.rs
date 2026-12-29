use super::*;
use crate::oracle::syntax::recognize_entities;

#[test]
fn zone_lists_support_arbitrary_length_connectors_and_preserve_parent_boundary() {
    for text in [
        "graveyards and libraries can't",
        "graveyards or libraries can't",
        "graveyard, library, graveyards, and libraries can't",
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
        assert_eq!(
            recognize_card_zone_list(&mut cursor).unwrap(),
            vec![CardZoneName::Graveyard, CardZoneName::Library]
        );
        assert_eq!(cursor.peek(), Some("can't"));
    }
    // A comma followed by neither a connector nor a zone is the parent's
    // boundary, not a dangling list continuation.
    let tokens = recognize_entities("library, rounded up");
    let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
    assert_eq!(
        recognize_card_zone_list(&mut cursor).unwrap(),
        vec![CardZoneName::Library]
    );
    assert_eq!(cursor.peek(), Some(","));
    // A connector before a word that names no zone is the parent's
    // coordinated predicate (`cards in their library and loses ...`).
    let tokens = recognize_entities("library and loses half their life");
    let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
    assert_eq!(
        recognize_card_zone_list(&mut cursor).unwrap(),
        vec![CardZoneName::Library]
    );
    assert_eq!(cursor.peek(), Some("and"));
}
#[test]
fn zone_child_rejects_dangling_connectors_and_unregistered_locations() {
    for text in [
        "graveyards or",
        "graveyards, and unknownlands",
        "unknownlands",
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
        assert!(recognize_card_zone_list(&mut cursor).is_err(), "{text}");
    }
}

#[test]
fn zone_complement_reads_one_holder_over_its_excluded_zones() {
    let tokens = recognize_entities("anywhere other than their hands.");
    let mut cursor = OracleTokenCursor::new("zone-complement", &tokens);
    assert_eq!(
        recognize_card_zone_set(&mut cursor).unwrap(),
        CardZoneSetNode::AllExcept(CardZoneComplementNode {
            excluded: vec![CardZoneName::Hand],
            holder: ZoneHolderWord::Their,
        })
    );
    assert_eq!(cursor.peek(), Some("."));
    let tokens = recognize_entities("anywhere other than the battlefield or exile.");
    let mut cursor = OracleTokenCursor::new("zone-complement", &tokens);
    assert!(recognize_card_zone_set(&mut cursor).is_err());
    // A listed set is unchanged.
    let tokens = recognize_entities("graveyards or exile.");
    let mut cursor = OracleTokenCursor::new("zone-complement", &tokens);
    assert_eq!(
        recognize_card_zone_set(&mut cursor).unwrap(),
        CardZoneSetNode::Listed(vec![CardZoneName::Graveyard, CardZoneName::Exile])
    );
}

/// One list uses one connector, and the verb `exile` opening its own object
/// is never a zone: `graveyard or hand and exile it` lists two zones and
/// leaves `and exile it` to the parent, while `graveyards and exile` keeps
/// its zone.
#[test]
fn zone_list_ends_before_a_mixed_connector_or_an_exile_verb() {
    let tokens = recognize_entities("graveyard or hand and exile it.");
    let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
    assert_eq!(
        recognize_card_zone_list(&mut cursor).unwrap(),
        vec![CardZoneName::Graveyard, CardZoneName::Hand]
    );
    assert_eq!(cursor.peek(), Some("and"));
    let tokens = recognize_entities("graveyard and exile that card.");
    let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
    assert_eq!(
        recognize_card_zone_list(&mut cursor).unwrap(),
        vec![CardZoneName::Graveyard]
    );
    assert_eq!(cursor.peek(), Some("and"));
    let tokens = recognize_entities("graveyards and exile.");
    let mut cursor = OracleTokenCursor::new("zone-list", &tokens);
    assert_eq!(
        recognize_card_zone_list(&mut cursor).unwrap(),
        vec![CardZoneName::Graveyard, CardZoneName::Exile]
    );
    assert_eq!(cursor.peek(), Some("."));
}
