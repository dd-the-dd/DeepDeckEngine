use deepdeck_oracle::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse_aura(name: &str, oracle_text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Enchantment — Aura".to_string(),
        mana_cost: Some("{2}{U}".to_string()),
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    })
}

#[test]
fn mismatched_source_duration_is_not_silently_linked() {
    // Table-driven: one row per former value-only duplicate test.
    for (_case, v0) in [
        (
            "mismatched_source_duration_is_not_silently_linked",
            "Enchant creature you control\nWhen this Aura enters, exile target creature other than enchanted creature until this enchantment leaves the battlefield. Enchanted creature becomes a copy of that creature until this Aura leaves the battlefield.",
        ),
        (
            "linked_copy_anaphora_rejects_a_different_object_kind",
            "Enchant creature you control\nWhen this Aura enters, exile target creature other than enchanted creature until this Aura leaves the battlefield. Enchanted creature becomes a copy of that card until this Aura leaves the battlefield.",
        ),
    ] {
        let parsed = parse_aura("Test Reflection", v0);

        assert_eq!(parsed.status, "unsupported");
        assert!(parsed.abilities[1].rule.is_none());
    }
}
