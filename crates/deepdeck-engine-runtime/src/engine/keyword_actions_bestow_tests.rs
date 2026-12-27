//! Runtime proofs of a composite bestow cost (`Bestow—{R}, Collect evidence
//! 6`, CR 702.103a, 701.59a): its validator and the graveyard exile paid by
//! a bestowed cast.
use super::*;

fn definition(id: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: mana_cost.to_string(),
        name: id.to_string(),
        power: type_line.contains("Creature").then(|| "2".to_string()),
        rules: Vec::new(),
        toughness: type_line.contains("Creature").then(|| "2".to_string()),
        type_line: type_line.to_string(),
    }
}

fn evidence_bestow(minimum: i64) -> Value {
    json!({
        "kind": "bestow",
        "manaCost": "{R}",
        "costs": [{
            "kind": "exileCardsWithTotalManaValue",
            "minimum": minimum,
            "namedAction": "collectEvidence",
        }],
    })
}

fn engine_with_graveyard(cards: &[(&str, &str)]) -> GameEngine {
    let mut filler = definition("bestow-filler", "Basic Land - Mountain", "");
    filler.power = None;
    filler.toughness = None;
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        97,
    )
    .expect("bestow test setup is valid");
    for (id, cost) in cards {
        let mut card = card_instance("player-0", &definition(id, "Sorcery", cost), 0);
        card.instance_id = (*id).to_string();
        engine.state.players[0].graveyard.push(card);
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

#[test]
fn a_bestow_ability_admits_only_a_collect_evidence_additional_cost() {
    assert!(bestow_additional_costs_supported(
        &json!({"kind":"bestow","manaCost":"{1}{G}"})
    ));
    assert!(bestow_additional_costs_supported(&evidence_bestow(6)));
    assert!(!bestow_additional_costs_supported(&json!({
        "kind": "bestow", "manaCost": "{R}", "costs": [],
    })));
    assert!(!bestow_additional_costs_supported(&json!({
        "kind": "bestow", "manaCost": "{R}", "costs": [{ "kind": "forage" }],
    })));
    assert_eq!(
        bestow_keyword_exile_cost(&evidence_bestow(6))
            .and_then(|cost| integer_value(&cost["minimum"])),
        Some(6)
    );
}

#[test]
fn a_bestowed_cast_exiles_the_declared_evidence_and_a_creature_cast_pays_nothing() {
    let mut engine =
        engine_with_graveyard(&[("evidence-a", "{2}{R}{R}"), ("evidence-b", "{1}{U}")]);
    let mut phoenix = definition("phoenix", "Enchantment Creature - Phoenix", "{2}{R}");
    phoenix.rules = vec![json!({
        "kind": "keywordAbility", "source": { "kind": "self" }, "ability": evidence_bestow(6),
    })];
    // Cast as a creature: the bestow cost is not paid.
    let creature_cast = BTreeMap::from([("useBestow".to_string(), json!(false))]);
    engine
        .apply_bestow_keyword_costs("player-0", &phoenix, Some("phoenix"), &creature_cast)
        .expect("a creature cast pays no bestow cost");
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
    // Too little evidence is refused.
    let short = BTreeMap::from([
        ("useBestow".to_string(), json!(true)),
        (BESTOW_EXILE_DECISION.to_string(), json!(["evidence-b"])),
    ]);
    assert!(
        engine
            .apply_bestow_keyword_costs("player-0", &phoenix, Some("phoenix"), &short)
            .is_err()
    );
    let paid = BTreeMap::from([
        ("useBestow".to_string(), json!(true)),
        (
            BESTOW_EXILE_DECISION.to_string(),
            json!(["evidence-a", "evidence-b"]),
        ),
    ]);
    engine
        .apply_bestow_keyword_costs("player-0", &phoenix, Some("phoenix"), &paid)
        .expect("total mana value 6 pays collect evidence 6");
    assert!(engine.state.players[0].graveyard.is_empty());
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "evidenceCollected")
    );
}
