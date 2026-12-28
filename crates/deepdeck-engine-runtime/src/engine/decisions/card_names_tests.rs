use super::*;

fn definition(name: &str, type_line: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": name, "name": name, "typeLine": type_line, "manaCost": "", "rules": [],
    }))
    .expect("a card definition")
}

fn asked(rules: Value) -> EngineDecisionRequest {
    let mut source = definition("Seal", "Artifact");
    source.rules = serde_json::from_value(rules).expect("rules");
    serde_json::from_value(json!({
        "id": "replacement:seal:chosenCardName",
        "kind": "replacementChoice",
        "playerId": "player-0",
        "sourceCard": {
            "instanceId": "seal", "definition": source, "controller": "player-0",
            "owner": "player-0",
        },
        "choice": {
            "kind": "cardNameSelection", "decisionId": "chosenCardName",
            "suggestions": ["Seen Card"], "prompt": "Choose a card name.",
        },
        "options": [],
    }))
    .expect("a decision")
}

fn known(name: &str) -> Result<Option<CardDefinition>, String> {
    Ok(match name {
        "Hidden Spell" => Some(definition(name, "Sorcery")),
        "Hidden Land" => Some(definition(name, "Land")),
        _ => None,
    })
}

#[test]
fn any_real_card_the_choice_may_name_is_accepted() {
    let nonland = json!([{
        "kind": "replacementEffect",
        "decisions": [{
            "kind": "chooseCardName", "id": "chosenCardName",
            "where": {"kind": "not", "operand": {"kind": "cardTypeContains", "value": "Land"}},
        }],
    }]);
    let request = asked(nonland);
    let named = |name: &str| stated_card_name(&request, name, known).map_err(|e| e.to_string());
    assert_eq!(named(" Hidden Spell ").unwrap(), "Hidden Spell");
    assert_eq!(named("seen card").unwrap(), "Seen Card");
    assert!(named("Hidden Land").unwrap_err().contains("may name"));
    assert!(named("Xyzzy").unwrap_err().contains("no card is named"));
    assert!(named("").is_err());
    // Without a catalog nothing can tell: the name is taken as stated.
    let unread = stated_card_name(&request, "Xyzzy", |_| Err("no catalog".to_string()));
    assert_eq!(unread.unwrap(), "Xyzzy");
}

#[test]
fn a_choice_among_offered_names_takes_no_other() {
    let mut request = asked(json!([]));
    assert!(stated_card_name(&request, "Hidden Land", known).is_ok());
    if let Some(DecisionChoice::CardNameSelection { decision_id, .. }) = &mut request.choice {
        decision_id.push_str(OFFERED_ONLY);
    }
    assert!(stated_card_name(&request, "Seen Card", known).is_ok());
    assert!(stated_card_name(&request, "Hidden Spell", known).is_err());
}
