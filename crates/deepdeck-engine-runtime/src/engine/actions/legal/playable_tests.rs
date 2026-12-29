//! What a player told its playable cards learns: a card is named exactly when
//! the full list has an action of it, and an opened card offers exactly the
//! list's actions, a number announced before what depends on it.

use super::super::super::*;
use super::perf_tests::*;
use super::proposal_tests::bolt_board;
use super::submission_tests::boards;
use std::collections::VecDeque;

/// By source, whether the full list has something else than mana for it.
fn listed(engine: &GameEngine, player: usize) -> BTreeMap<String, bool> {
    let mut sources = BTreeMap::new();
    for action in engine.try_legal_priority_actions(player).unwrap() {
        if let Some(source) = &action.card_instance_id {
            *sources.entry(source.clone()).or_default() |=
                !action_selection_frame::is_mana_ability(&action);
        }
    }
    sources
}

#[test]
fn a_card_is_playable_exactly_when_the_full_list_has_an_action_of_it() {
    for (name, engine, player) in boards() {
        let before = serde_json::to_string(&engine.state).unwrap();
        let started = Instant::now();
        let (cards, sourceless) = engine.playable_cards(&engine.discovery(), player).unwrap();
        eprintln!(
            "[playable] {name}: {} in {:?}",
            cards.len(),
            started.elapsed()
        );
        assert_eq!(before, serde_json::to_string(&engine.state).unwrap());
        let told = cards
            .iter()
            .map(|card| (card.card_instance_id.clone(), !card.mana_only))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(told, listed(&engine, player), "{name}");
        let list = engine.try_legal_priority_actions(player).unwrap();
        let expected = list
            .iter()
            .filter(|action| {
                action.card_instance_id.is_none() && action.kind != ActionKind::PassPriority
            })
            .count();
        assert_eq!(sourceless.len(), expected, "{name}");
    }
}

fn identity(action: &LegalAction) -> String {
    let mut action = action.clone();
    action.id.clear();
    // Which sources pay is told again for each question.
    serde_json::to_string(&(
        &action.kind,
        &action.label,
        &action.decisions,
        &action.targets,
    ))
    .unwrap()
}

#[test]
fn an_opened_card_offers_the_actions_of_the_full_list() {
    for (name, engine, player) in boards() {
        let list = engine.try_legal_priority_actions(player).unwrap();
        let discovery = engine.discovery();
        for source in listed(&engine, player).keys() {
            let expected = list
                .iter()
                .filter(|action| action.card_instance_id.as_ref() == Some(source))
                .map(identity)
                .collect::<BTreeSet<_>>();
            let open = ActionSelection::default();
            let (opened, numbers) = engine
                .opened_choices(&discovery, player, source, &open)
                .unwrap();
            assert!(!opened.is_empty(), "{name}: {source}");
            if numbers.is_empty() {
                let opened = opened.iter().map(identity).collect::<BTreeSet<_>>();
                assert_eq!(opened, expected, "{name}: {source}");
                continue;
            }
            // Announced, each number brings back its own actions.
            for number in &numbers {
                let values = list
                    .iter()
                    .filter(|action| action.card_instance_id.as_ref() == Some(source))
                    .filter_map(|action| action.decisions.get(&number.decision_id)?.as_i64())
                    .collect::<BTreeSet<_>>();
                assert!(!values.is_empty(), "{name}: {source} {number:?}");
                if let Some(minimum) = number.minimum {
                    assert_eq!(values.first(), Some(&minimum), "{name}: {source}");
                }
                for value in [values.first(), values.last()].into_iter().flatten() {
                    let announced = ActionSelection {
                        decisions: BTreeMap::from([(
                            number.decision_id.clone(),
                            Value::from(*value),
                        )]),
                        ..ActionSelection::default()
                    };
                    let (narrowed, _) = engine
                        .opened_choices(&discovery, player, source, &announced)
                        .unwrap();
                    assert!(!narrowed.is_empty(), "{name}: {source} at {value}");
                    for action in &narrowed {
                        assert_eq!(
                            action.decisions.get(&number.decision_id),
                            Some(&Value::from(*value))
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_projection_derived_from_its_parent_is_the_direct_one() {
    let mut boards = boards();
    boards.push(("filters".to_string(), filters_board(), 0));
    boards.push(("cloudpost".to_string(), cloudpost_board(), 0));
    let mut derived = 0;
    for (_, engine, player) in &boards {
        derived += mana_postcost_ordered::check_derived_projections(|| {
            engine.playable_cards(&engine.discovery(), *player).unwrap();
        });
    }
    assert!(derived > 0);
}

enum Step {
    Open(&'static str),
    Close,
    Take,
}

/// Player 0 is told its playable cards and answers by script, then passes.
#[derive(Default)]
struct Told {
    script: VecDeque<Step>,
    settled: Option<String>,
    /// Per round: the cards, what is opened, the offered count, the refusal.
    rounds: Vec<(usize, Option<String>, usize, Option<&'static str>)>,
}

impl DecisionProvider for Told {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        let settled = self.settled.take();
        Ok(request
            .options
            .iter()
            .position(|action| match &settled {
                Some(id) => action.id == *id,
                None => action.kind == ActionKind::PassPriority,
            })
            .expect("the settled action is an option"))
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        self.told_playable_cards(player_id)
    }

    fn told_playable_cards(&self, player_id: &str) -> bool {
        player_id == "player-0"
    }

    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.rounds.push((
            request.playable.len(),
            request.opened.map(|opened| opened.card_instance_id.clone()),
            request.decision.options.len(),
            request.refusal.map(ProposalRefusal::name),
        ));
        Ok(match self.script.pop_front() {
            Some(Step::Open(source)) => PriorityProposal::Open(source.to_string()),
            Some(Step::Close) => PriorityProposal::Close,
            Some(Step::Take) => {
                let action = request.decision.options.first().expect("an option");
                self.settled = Some(action.id.clone());
                PriorityProposal::Choose(action.id.clone())
            }
            None => PriorityProposal::Pass,
        })
    }
}

#[test]
fn a_card_is_opened_put_back_and_played() {
    const BOLT: &str = "player-0:Bolt:1";
    let mut engine = bolt_board();
    let mut player = Told {
        script: VecDeque::from([
            Step::Open("nothing"),
            Step::Open(BOLT),
            Step::Open("nothing"),
            Step::Close,
            Step::Open(BOLT),
            Step::Take,
        ]),
        ..Told::default()
    };
    let hand = engine.state.players[0].hand.len();
    engine.run_priority_window(&mut player).unwrap();
    let opened = player
        .rounds
        .iter()
        .map(|(_, opened, ..)| opened.as_deref())
        .take(6)
        .collect::<Vec<_>>();
    // A refused card leaves the opened one as it was.
    assert_eq!(
        opened,
        [None, None, Some(BOLT), Some(BOLT), None, Some(BOLT)]
    );
    assert_eq!(
        player.rounds[0].2, 1,
        "only passing before a card is opened"
    );
    assert!(player.rounds[1].3.is_some() && player.rounds[3].3.is_some());
    assert!(player.rounds[2].2 > 1);
    assert!(
        player
            .rounds
            .iter()
            .take(6)
            .all(|round| round.0 == player.rounds[0].0)
    );
    assert_eq!(engine.state.players[0].hand.len(), hand - 1);
}
