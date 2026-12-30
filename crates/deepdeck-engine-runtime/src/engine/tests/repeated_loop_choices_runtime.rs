//! Which answers the Engine repeats while a player repeats an action (CR
//! 732.2a): those a player asked to repeat, for the decision it answered. A
//! decision that is not the same any more is that player's again.
use super::parsed_card_support::stack_for;
use super::*;

/// Answers with `answer`, says `policy` to `repeat, or ask me again?`, and
/// keeps the labels it was shown.
struct Player {
    answer: &'static str,
    policy: Option<usize>,
    asked: Vec<Vec<String>>,
}

impl DecisionProvider for Player {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let labels = request
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect::<Vec<_>>();
        let index = labels
            .iter()
            .position(|label| label == self.answer)
            .expect("the answer is offered");
        self.asked.push(labels);
        Ok(index)
    }

    fn choose_loop_shortcut_policy(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(self.policy.expect("the policy is asked"))
    }
}

fn decision(kind: DecisionKind, player_id: &str, labels: &[&str]) -> EngineDecisionRequest {
    let options = labels
        .iter()
        .map(|label| LegalAction {
            id: format!("option:{label}"),
            kind: match (&kind, *label) {
                (DecisionKind::Priority, "Pass") => ActionKind::PassPriority,
                (DecisionKind::Priority, _) => ActionKind::CastSpell,
                _ => ActionKind::ChooseResolution,
            },
            player_id: player_id.to_string(),
            label: (*label).to_string(),
            card_instance_id: (*label != "Pass").then(|| format!("card-{label}")),
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        })
        .collect();
    EngineDecisionRequest {
        decided_by_player_id: None,
        id: "decision".to_string(),
        kind,
        player_id: player_id.to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options,
    }
}

/// `player-0` repeats an action; each iteration asks one decision of
/// `requests`, with `stacks` objects below. Returns how many it answered.
fn answered(player: &mut Player, iterations: &[(EngineDecisionRequest, &[&str])]) -> usize {
    let mut engine = test_engine(2);
    {
        let mut provider = LoopShortcutDecisionProvider::new(&mut *player);
        provider.begin_loop_shortcut("player-0", "repeated", 10);
        for (request, stack) in iterations {
            provider.begin_loop_iteration("player-0", "repeated");
            engine.state.stack = stack
                .iter()
                .map(|id| {
                    stack_for(
                        test_instance(id, test_definition(id, "Artifact"), "player-0"),
                        "activatedAbility",
                    )
                })
                .collect();
            provider
                .choose(&engine.state, request)
                .expect("the decision is answered");
        }
    }
    player.asked.len()
}

fn player(answer: &'static str) -> Player {
    Player {
        answer,
        policy: Some(0),
        asked: Vec::new(),
    }
}

#[test]
fn a_repeated_choice_is_asked_again_once_it_offers_something_new() {
    let rooms = |labels: &[&str]| decision(DecisionKind::ResolutionChoice, "player-0", labels);
    let same = rooms(&["Goblin Lair", "Mine Tunnels"]);
    let mut repeats = player("Goblin Lair");
    assert_eq!(
        answered(&mut repeats, &[(same.clone(), &[]), (same.clone(), &[])]),
        1,
        "the same choice is repeated"
    );
    let mut new_room = player("Goblin Lair");
    let other = rooms(&["Goblin Lair", "Mine Tunnels", "Storeroom"]);
    assert_eq!(answered(&mut new_room, &[(same, &[]), (other, &[])]), 2);
}

#[test]
fn a_repeated_pass_is_asked_again_once_the_player_holds_a_response() {
    let priority = |labels: &[&str]| decision(DecisionKind::Priority, "player-1", labels);
    let shock = priority(&["Pass", "Shock"]);
    let mut repeats = player("Pass");
    assert_eq!(
        answered(
            &mut repeats,
            &[(shock.clone(), &["loop"]), (shock.clone(), &["loop"])]
        ),
        1,
        "the same pass is repeated"
    );
    let mut response = player("Pass");
    let counterspell = priority(&["Pass", "Shock", "Counterspell"]);
    assert_eq!(
        answered(
            &mut response,
            &[(shock.clone(), &["loop"]), (counterspell, &["loop"])]
        ),
        2
    );
    let mut other_object = player("Pass");
    assert_eq!(
        answered(
            &mut other_object,
            &[(shock.clone(), &["loop"]), (shock, &["other"])]
        ),
        2,
        "it passed on another object"
    );
}
