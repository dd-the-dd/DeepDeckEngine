//! Priority by proposal: opening a source offers exactly the full list's
//! actions of that source, a proposal the rules do not allow is refused, and a
//! game played by proposals is the game played from the lists.

use super::super::super::*;
use super::full_legal_priority_computations;
use super::perf_tests::*;
use std::collections::VecDeque;

fn objects(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| {
            [
                &player.hand,
                &player.battlefield,
                &player.graveyard,
                &player.exile,
                &player.command_zone,
            ]
        })
        .flatten()
        .map(|card| card.instance_id.clone())
        .collect()
}

#[test]
fn opening_a_source_offers_exactly_its_actions_of_the_full_list() {
    let mut boards = vec![
        ("modal", modal_board()),
        ("land", land_board()),
        ("commander_signet", commander_signet_board()),
        ("dual_lands", dual_lands_board()),
        ("foreign_grant", foreign_mana_grant_board()),
        ("tron_upkeep", tron_board(false)),
    ];
    // Minutes per board in a debug build: compared in the benchmark runs.
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_some() {
        boards.extend([
            ("aluren", aluren_board()),
            ("confluence", confluence_board()),
            ("salvo", salvo_board()),
            ("cloudpost", cloudpost_board()),
            ("filters", filters_board()),
            ("ugin", ugin_board()),
            ("granted_mana", granted_mana_board()),
            ("tower", tower_board()),
            ("tron_main", tron_board(true)),
        ]);
    }
    for (name, engine) in boards {
        let list = engine.try_legal_priority_actions(0).unwrap();
        let mut sources = objects(&engine);
        for action in &list {
            let source = action.card_instance_id.clone().unwrap_or_default();
            if action.card_instance_id.is_some() && !sources.contains(&source) {
                sources.push(source);
            }
        }
        for source in sources {
            let expected = list
                .iter()
                .filter(|action| action.card_instance_id.as_ref() == Some(&source))
                .cloned()
                .collect::<Vec<_>>();
            let opened = engine.legal_priority_actions_of_source(0, &source).unwrap();
            assert_eq!(opened, expected, "{name}: {source}");
        }
    }
}

/// What a scripted player proposes in one round.
#[derive(Clone)]
enum Step {
    Pass,
    All,
    Open(&'static str),
    /// Chooses the first action the round offers besides passing.
    First,
    /// Chooses the action chosen or refused before.
    Again,
    Choose(&'static str),
}

const BOLT: &str = "player-0:Bolt:1";
const FLASH: &str = "player-1:Bolt:9";
const PEAK: &str = "player-0:Mountain:2";

/// Player 0 proposes by script, then passes; player 1 is asked from lists and
/// passes.
#[derive(Default)]
struct Scripted {
    script: VecDeque<Step>,
    settled: Option<String>,
    remembered: String,
    refusals: Vec<&'static str>,
    /// The option count of each priority decision asked from a full list.
    listed: Vec<usize>,
}

impl DecisionProvider for Scripted {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        let settled = self.settled.take();
        if settled.is_none() {
            self.listed.push(request.options.len());
        }
        Ok(request
            .options
            .iter()
            .position(|action| match &settled {
                Some(id) => action.id == *id,
                None => action.kind == ActionKind::PassPriority,
            })
            .expect("the settled action is an option"))
    }

    fn proposes_priority_actions(&self, player_id: &str) -> bool {
        player_id == "player-0"
    }

    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.refusals
            .extend(request.refusal.map(ProposalRefusal::name));
        let offered = &request.decision.options;
        Ok(match self.script.pop_front().unwrap_or(Step::Pass) {
            Step::Pass => {
                self.settled = offered
                    .iter()
                    .find(|action| action.kind == ActionKind::PassPriority)
                    .map(|action| action.id.clone());
                PriorityProposal::Pass
            }
            Step::All => PriorityProposal::All,
            Step::Open(source) => {
                if let Some(action) = offered
                    .iter()
                    .find(|action| action.kind != ActionKind::PassPriority)
                {
                    self.remembered = action.id.clone();
                }
                PriorityProposal::Open(source.to_string())
            }
            Step::First => {
                let action = offered
                    .iter()
                    .find(|action| action.kind != ActionKind::PassPriority)
                    .expect("the opened source has an action");
                self.settled = Some(action.id.clone());
                PriorityProposal::Choose(action.id.clone())
            }
            Step::Again => PriorityProposal::Choose(self.remembered.clone()),
            Step::Choose(id) => PriorityProposal::Choose(id.to_string()),
        })
    }
}

pub(super) fn bolt_board() -> GameEngine {
    let bolt = compiled(
        "Bolt",
        "Instant",
        "{R}",
        "Bolt deals 3 damage to target player.",
        None,
    );
    let mut engine = empty_engine();
    engine.state.players[0].hand = vec![card_instance("player-0", &bolt, 1)];
    engine.state.players[0].battlefield = vec![card_instance("player-0", &mountain(), 2)];
    engine.state.players[1].hand = vec![card_instance("player-1", &bolt, 9)];
    engine.state.players[1].battlefield = vec![card_instance("player-1", &mountain(), 8)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Plays one priority window on `bolt_board`: the scripted player, the full
/// lists computed during it, and the life totals after it.
fn window(script: &[Step]) -> (Scripted, usize, [i32; 2]) {
    let mut engine = bolt_board();
    let mut player = Scripted {
        script: script.iter().cloned().collect(),
        ..Scripted::default()
    };
    let before = full_legal_priority_computations();
    engine.run_priority_window(&mut player).unwrap();
    assert!(engine.state.stack.is_empty());
    let life = [engine.state.players[0].life, engine.state.players[1].life];
    (player, full_legal_priority_computations() - before, life)
}

#[test]
fn a_proposed_pass_or_cast_never_lists_the_players_actions() {
    // Only the other player's list is computed.
    let (player, lists, life) = window(&[Step::Pass]);
    assert_eq!((lists, life), (1, [20, 20]));
    assert!(player.refusals.is_empty());

    // The caster's three decisions list nothing; the other player answers
    // the Bolt, then the empty stack.
    let (player, lists, life) = window(&[Step::Open(BOLT), Step::First]);
    assert_eq!(lists, 2);
    assert_eq!(life.iter().sum::<i32>(), 37, "the Bolt resolved");
    assert!(player.refusals.is_empty());

    // Opening a source commits to nothing.
    let (player, lists, life) = window(&[Step::Open(BOLT), Step::Pass]);
    assert_eq!((lists, life), (1, [20, 20]));
    assert!(player.refusals.is_empty());

    // `all` is today's decision: pass, Mountain's mana and the two Bolts.
    let (player, _, life) = window(&[Step::All]);
    assert_eq!(life, [20, 20]);
    let list = bolt_board().try_legal_priority_actions(0).unwrap().len();
    assert_eq!(player.listed[0], list);
}

#[test]
fn an_illegal_proposal_is_refused_then_asked_from_the_list() {
    // Another player's hidden card and an unknown object read the same.
    let (player, _, life) = window(&[Step::Open(FLASH), Step::Open("no such card")]);
    assert_eq!(player.refusals, ["noLegalAction", "noLegalAction"]);
    assert_eq!(life, [20, 20]);

    // An action is offered only while its source is the one open.
    let (player, _, life) = window(&[
        Step::Open(BOLT),
        Step::Open(PEAK),
        Step::Again,
        Step::Open(FLASH),
        Step::Again,
    ]);
    assert_eq!(player.refusals, ["actionNotOffered", "noLegalAction"]);
    assert_eq!(life, [20, 20]);
    let list = bolt_board().try_legal_priority_actions(0).unwrap().len();
    assert_eq!(player.listed[0], list, "the third refusal lists everything");

    // Opening forever is bounded too.
    let (player, _, _) = window(&vec![Step::Open(BOLT); 20]);
    assert_eq!(player.listed[0], list);
    let (player, _, _) = window(&vec![Step::Choose("cast:invented"); 20]);
    assert_eq!(player.listed[0], list);
}

/// Proposes one free creature again and again, and stops when the engine
/// offers to shortcut the loop.
#[derive(Default)]
struct Looper {
    settled: Option<String>,
    offered: bool,
    casts: usize,
}

const LION: &str = "player-0:Whitemane Lion:1";

impl DecisionProvider for Looper {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        let settled = self.settled.take();
        self.offered |= request
            .options
            .iter()
            .any(|action| action.kind == ActionKind::ProposeLoopShortcut);
        let casting = settled.is_none() && state.stack.is_empty() && !self.offered;
        let index = request.options.iter().position(|action| match &settled {
            Some(id) => action.id == *id,
            None if casting => action.card_instance_id.as_deref() == Some(LION),
            None => action.kind == ActionKind::PassPriority,
        });
        self.casts += usize::from(casting && index.is_some());
        Ok(index.unwrap_or(request.options.len() - 1))
    }

    /// The legacy repetition count of a repeated action.
    fn choose_number(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        Ok(20)
    }

    fn proposes_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        let options = &request.decision.options;
        let looping =
            request.decision.player_id == "player-0" && state.stack.is_empty() && !self.offered;
        if looping && request.opened_card_instance_id.is_none() && request.refusal.is_none() {
            return Ok(PriorityProposal::Open(LION.to_string()));
        }
        let chosen = options
            .iter()
            .find(|action| (action.kind == ActionKind::PassPriority) != looping)
            .expect("the Lion is castable");
        self.settled = Some(chosen.id.clone());
        if looping {
            self.casts += 1;
            Ok(PriorityProposal::Choose(chosen.id.clone()))
        } else {
            Ok(PriorityProposal::Pass)
        }
    }
}

/// Whitemane Lion, free with Aluren, returns itself to its owner's hand.
pub(super) fn lion_loop_board() -> GameEngine {
    let mut engine = empty_engine();
    engine.state.players[0].battlefield = vec![card_instance(
        "player-0",
        &compiled(
            "Aluren",
            "Enchantment",
            "{2}{G}{G}",
            "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
            None,
        ),
        2,
    )];
    engine.state.players[0].hand = vec![card_instance(
        "player-0",
        &compiled(
            "Whitemane Lion",
            "Creature — Cat",
            "{1}{W}",
            "Flash\nWhen this creature enters, return a creature you control to its owner's hand.",
            Some("2/2"),
        ),
        1,
    )];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

#[test]
fn a_loop_of_proposals_is_still_offered_as_a_shortcut() {
    let mut engine = lion_loop_board();
    let mut looper = Looper::default();
    engine.run_priority_window(&mut looper).unwrap();
    assert!(looper.offered, "{} casts without an offer", looper.casts);
    // Two iterations make the offer; the first ones may be unlisted.
    assert!(looper.casts <= 4, "{} casts", looper.casts);
}

/// Answers a game at random and keeps the answers.
///
/// A priority id starts again in each window of a turn; the event count tells
/// those decisions apart.
struct Recorder {
    player: RandomAi,
    priority: BTreeMap<(usize, String), LegalAction>,
    other: VecDeque<(String, usize)>,
    numbers: VecDeque<(String, i32)>,
}

impl DecisionProvider for Recorder {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let index = self.player.choose(state, request)?;
        if request.kind == DecisionKind::Priority {
            self.priority.insert(
                (state.events.len(), request.id.clone()),
                request.options[index].clone(),
            );
        } else {
            self.other.push_back((request.id.clone(), index));
        }
        Ok(index)
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let number = self.player.choose_number(state, request)?;
        self.numbers.push_back((request.id.clone(), number));
        Ok(number)
    }
}

/// Plays a recorded game again by proposing its actions.
struct Replayer(Recorder);

impl DecisionProvider for Replayer {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind == DecisionKind::Priority {
            let recorded = self
                .0
                .priority
                .get(&(state.events.len(), request.id.clone()));
            return Ok(request
                .options
                .iter()
                .position(|action| match recorded {
                    Some(recorded) => action == recorded,
                    None => action.kind == ActionKind::PassPriority,
                })
                .unwrap_or_else(|| panic!("{} no longer offers its action", request.id)));
        }
        let (id, index) = self.0.other.pop_front().expect("a recorded answer");
        assert_eq!(id, request.id);
        Ok(index)
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let (id, number) = self.0.numbers.pop_front().expect("a recorded number");
        assert_eq!(id, request.id);
        Ok(number)
    }

    fn proposes_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        assert_eq!(request.refusal, None);
        Ok(
            match self
                .0
                .priority
                .get(&(state.events.len(), request.decision.id.clone()))
            {
                None => PriorityProposal::Pass,
                Some(action) if action.kind == ActionKind::PassPriority => PriorityProposal::Pass,
                Some(action) => match (&action.card_instance_id, request.opened_card_instance_id) {
                    (Some(source), None) => PriorityProposal::Open(source.clone()),
                    (Some(_), Some(_)) => PriorityProposal::Choose(action.id.clone()),
                    (None, _) => PriorityProposal::All,
                },
            },
        )
    }
}

/// Plays one seeded random game from the lists and again by proposals.
/// Returns the full lists and the time of each.
fn both_ways(cards: &[CardDefinition], seed: u64, turns: u32) -> [(usize, Duration); 2] {
    let setup = GameSetup {
        players: (0..2)
            .map(|n| PlayerDeck {
                id: format!("player-{n}"),
                name: format!("Player {n}"),
                starting_life: 20,
                cards: cards.to_vec(),
            })
            .collect(),
        opening_hand_size: 7,
        starting_player: 0,
    };
    let play = |provider: &mut dyn DecisionProvider| {
        let mut engine = GameEngine::new(setup.clone(), seed).unwrap();
        let lists = full_legal_priority_computations();
        let started = Instant::now();
        engine.run_dyn(provider, turns).unwrap();
        let elapsed = started.elapsed();
        (
            (full_legal_priority_computations() - lists, elapsed),
            serde_json::to_value(&engine.state).unwrap(),
        )
    };
    let mut recorder = Recorder {
        player: RandomAi::seeded(seed),
        priority: BTreeMap::new(),
        other: VecDeque::new(),
        numbers: VecDeque::new(),
    };
    let (listed, listed_state) = play(&mut recorder);
    let mut replayer = Replayer(recorder);
    let (proposed, proposed_state) = play(&mut replayer);
    assert_eq!(listed_state, proposed_state, "seed {seed}");
    [listed, proposed]
}

#[test]
fn a_game_of_proposals_is_the_game_of_the_lists() {
    let creature = |name: &str, cost: &str, text: &str| {
        compiled(name, "Creature — Goblin", cost, text, Some("2/2"))
    };
    let pinger = creature(
        "Pinger",
        "{1}{R}",
        "{T}: Pinger deals 1 damage to any target.",
    );
    let kinds = [
        mountain(),
        mountain(),
        mountain(),
        compiled(
            "Bolt",
            "Instant",
            "{R}",
            "Bolt deals 3 damage to any target.",
            None,
        ),
        pinger,
        creature("Runner", "{R}", "Haste"),
        compiled(
            "Blaze",
            "Sorcery",
            "{X}{R}",
            "Blaze deals X damage to any target.",
            None,
        ),
    ];
    let cards = kinds.iter().cycle().take(40).cloned().collect::<Vec<_>>();
    let (mut listed, mut proposed) = (0, 0);
    for seed in 0..4 {
        let [before, after] = both_ways(&cards, seed, 12);
        listed += before.0;
        proposed += after.0;
    }
    assert!(
        listed > 400 && proposed * 10 < listed,
        "{listed} full lists, {proposed} by proposals"
    );
}

/// Whole random games with the cards of the performance boards, from the
/// lists and by proposals. Runs only with `DEEPDECK_PERF_BENCH=1`.
#[test]
fn whole_game_proposal_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    for (name, board) in [
        ("cloudpost", cloudpost_board()),
        ("filters", filters_board()),
        ("ugin", ugin_board()),
        ("tower", tower_board()),
        ("tron", tron_board(true)),
        ("land", land_board()),
    ] {
        let kinds = board
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter().chain(&player.hand))
            .filter(|card| !card.definition.type_line.contains("Token"))
            .map(|card| card.definition.to_definition())
            .collect::<Vec<_>>();
        let cards = kinds.iter().cycle().take(60).cloned().collect::<Vec<_>>();
        for seed in 0..3 {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                both_ways(&cards, seed, 16)
            }));
            match run {
                Ok([listed, proposed]) => println!(
                    "[whole-game] {name} seed={seed} lists={}/{}ms proposals={}/{}ms",
                    listed.0,
                    listed.1.as_millis(),
                    proposed.0,
                    proposed.1.as_millis()
                ),
                Err(_) => println!("[whole-game] {name} seed={seed} did not finish"),
            }
        }
    }
}
