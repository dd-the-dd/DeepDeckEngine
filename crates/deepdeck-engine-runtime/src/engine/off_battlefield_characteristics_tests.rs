//! A card's own characteristics outside the battlefield (CR 604.3).
use super::*;

fn grist() -> CardDefinition {
    serde_json::from_value(json!({
        "id": "grist", "name": "Grist", "typeLine": "Legendary Planeswalker \u{2014} Grist",
        "manaCost": "{1}{B}{G}",
        "rules": [{
            "kind": "characteristicsOutsideBattlefield", "source": {"kind": "self"},
            "cardTypes": ["Creature"], "subtypes": ["Insect"], "power": 1, "toughness": 1,
        }],
    }))
    .unwrap()
}

#[test]
fn outside_the_battlefield_the_card_is_also_a_one_one_insect_creature() {
    let mut card = card_instance("player-0", &grist(), 0);
    apply_off_battlefield_characteristics(&mut card);
    assert_eq!(
        card.definition.type_line,
        "Legendary Planeswalker Creature \u{2014} Grist Insect"
    );
    assert_eq!(card.definition.power.as_deref(), Some("1"));
    assert_eq!(card.definition.toughness.as_deref(), Some("1"));
    // Applying twice adds nothing twice.
    apply_off_battlefield_characteristics(&mut card);
    assert_eq!(
        card.definition.type_line,
        "Legendary Planeswalker Creature \u{2014} Grist Insect"
    );
    // On the battlefield the printed planeswalker applies again.
    restore_battlefield_characteristics(&mut card);
    assert_eq!(
        card.definition.type_line,
        "Legendary Planeswalker \u{2014} Grist"
    );
    assert_eq!(card.definition.power, None);
}

#[test]
fn a_card_without_the_ability_is_unchanged_and_a_malformed_rule_is_refused() {
    let mut plain = grist();
    plain.rules.clear();
    let mut card = card_instance("player-0", &plain, 1);
    apply_off_battlefield_characteristics(&mut card);
    assert_eq!(
        card.definition.type_line,
        "Legendary Planeswalker \u{2014} Grist"
    );
    assert!(!off_battlefield_rule_supported(&json!({
        "kind": "characteristicsOutsideBattlefield", "source": {"kind": "self"},
        "cardTypes": [], "subtypes": [],
    })));
    assert!(off_battlefield_rule_supported(&grist().rules[0]));
}
