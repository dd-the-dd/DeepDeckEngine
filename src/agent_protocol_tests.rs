use super::*;
use crate::engine::{ActionKind, DecisionKind, LegalAction};

fn option(id: &str, cards: &[&str]) -> LegalAction {
    LegalAction {
        id: id.to_string(),
        kind: ActionKind::ChooseResolution,
        player_id: "player-1".to_string(),
        label: String::new(),
        card_instance_id: None,
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([("sacrifice".to_string(), json!(cards))]),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    }
}

/// A one-card selection over two candidates whose options preview each card,
/// the second option naming the second candidate.
fn selection() -> EngineDecisionRequest {
    EngineDecisionRequest {
        decided_by_player_id: None,
        id: "resolution:stack-1:sacrifice".to_string(),
        kind: DecisionKind::ResolutionChoice,
        player_id: "player-1".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: Some(DecisionChoice::CardSelection {
            decision_id: "sacrifice".to_string(),
            candidate_card_instance_ids: vec!["bear".to_string(), "wurm".to_string()],
            minimum: 1,
            maximum: 1,
            prompt: "Choose 1 permanent(s) to sacrifice".to_string(),
            set_constraints: Vec::new(),
        }),
        options: vec![
            option("pick-bear", &["bear"]),
            option("pick-wurm", &["wurm"]),
        ],
    }
}

fn reply(action_id: Option<&str>, cards: Option<&[&str]>) -> AgentReply {
    AgentReply {
        message_type: "decisionSubmitted".to_string(),
        request_id: "resolution:stack-1:sacrifice".to_string(),
        action_id: action_id.map(ToOwned::to_owned),
        number_value: None,
        card_instance_ids: cards.map(|cards| cards.iter().map(|c| c.to_string()).collect()),
        proposal: None,
        card_instance_id: None,
        choices: None,
    }
}

#[test]
fn an_option_id_answers_a_card_selection_with_the_cards_it_names() {
    // The second option, not the first candidate.
    assert_eq!(
        agent_card_selection(&selection(), reply(Some("pick-wurm"), None)).unwrap(),
        vec!["wurm".to_string()]
    );
    // Explicit cards still answer the selection directly.
    assert_eq!(
        agent_card_selection(&selection(), reply(None, Some(&["wurm"]))).unwrap(),
        vec!["wurm".to_string()]
    );
}

#[test]
fn a_card_selection_answer_naming_no_offered_option_or_card_is_rejected() {
    let unknown = agent_card_selection(&selection(), reply(Some("pick-dragon"), None))
        .unwrap_err()
        .to_string();
    assert!(unknown.contains("pick-dragon"), "{unknown}");
    assert!(agent_card_selection(&selection(), reply(None, None)).is_err());
    // An option id is not a card id.
    assert!(agent_card_selection(&selection(), reply(None, Some(&["pick-wurm"]))).is_err());
}

#[test]
fn an_agent_picks_an_offered_card_name_or_states_one() {
    let mut asked = selection();
    asked.choice = Some(DecisionChoice::CardNameSelection {
        decision_id: "book:offered".to_string(),
        suggestions: vec!["Seen Card".to_string()],
        prompt: "Choose a card name.".to_string(),
    });
    let mut seen = option("name:0", &[]);
    seen.decisions = BTreeMap::from([("book:offered".to_string(), json!(["Seen Card"]))]);
    asked.options = vec![seen];
    let answer = |id: &str| agent_card_name(&asked, reply(Some(id), None));
    assert_eq!(answer("name:0").unwrap(), "Seen Card");
    assert_eq!(answer("cardName:seen card").unwrap(), "Seen Card");
    // This decision takes one of the offered names only (a spellbook).
    assert!(answer("cardName:Another Card").is_err());
    assert!(answer("name:1").is_err());
}

/// An agent's set that breaks a constraint stated in the decision is refused
/// as it arrives: the session then makes a legal choice for the seat, and
/// the resolving effect never sees the illegal one.
#[test]
fn a_card_selection_breaking_a_stated_constraint_is_rejected() {
    let mut request = selection();
    let Some(DecisionChoice::CardSelection {
        maximum,
        set_constraints,
        ..
    }) = &mut request.choice
    else {
        panic!("a card selection");
    };
    *maximum = 2;
    set_constraints.push(crate::engine::SelectionConstraint::DistinctValues {
        property: "name".to_string(),
        values: [("bear", "Bear"), ("wurm", "Bear")]
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .into(),
    });
    let refusal = agent_card_selection(&request, reply(None, Some(&["bear", "wurm"])))
        .unwrap_err()
        .to_string();
    assert!(refusal.contains("must differ in name"), "{refusal}");
    assert!(agent_card_selection(&request, reply(None, Some(&["bear"]))).is_ok());
}
