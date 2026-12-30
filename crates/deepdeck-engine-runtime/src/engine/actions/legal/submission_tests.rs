//! Priority by submission: the player states an action and the engine checks
//! it. Every action of the full list is accepted as stated, and what the rules
//! do not allow is refused with its reason.

use super::super::super::*;
use super::full_legal_priority_computations;
use super::perf_tests::*;
use super::proposal_tests::{bolt_board, lion_loop_board};

/// What a player says of a listed action: everything that tells it from the
/// other actions of its source, and nothing about its payment.
fn statement(action: &LegalAction, siblings: &[&LegalAction]) -> ActionSelection {
    let mut stated = ActionSelection {
        targets: action.targets.clone(),
        ..ActionSelection::default()
    };
    let ids = siblings
        .iter()
        .flat_map(|sibling| sibling.decisions.keys())
        .collect::<BTreeSet<_>>();
    // How the costs are paid is the engine's to complete.
    let paid = |id: &str| {
        id.starts_with("__") || id.contains("ayment") || id.contains("Paid") || id.contains("mana")
    };
    for id in ids.into_iter().filter(|id| !paid(id)) {
        let value = action.decisions.get(id);
        if siblings
            .iter()
            .any(|sibling| sibling.decisions.get(id) != value)
        {
            stated
                .decisions
                .insert(id.clone(), value.cloned().unwrap_or(Value::Null));
        }
    }
    stated
}

fn unnamed(action: &LegalAction) -> LegalAction {
    LegalAction {
        id: String::new(),
        ..action.clone()
    }
}

pub(super) fn boards() -> Vec<(String, GameEngine, usize)> {
    let mut boards = vec![
        ("modal", modal_board()),
        ("land", land_board()),
        ("commander_signet", commander_signet_board()),
        ("dual_lands", dual_lands_board()),
        ("foreign_grant", foreign_mana_grant_board()),
        ("tron_upkeep", tron_board(false)),
    ];
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_some() {
        boards.extend([
            ("aluren", aluren_board()),
            ("salvo", salvo_board()),
            ("cloudpost", cloudpost_board()),
            ("filters", filters_board()),
            ("ugin", ugin_board()),
            ("granted_mana", granted_mana_board()),
            ("tower", tower_board()),
            ("tron_main", tron_board(true)),
        ]);
    }
    boards
        .into_iter()
        .map(|(name, engine)| (name.to_string(), engine, 0))
        .chain(recorded_states())
        .collect()
}

#[test]
fn every_listed_action_is_accepted_as_stated() {
    let mut refused = Vec::new();
    for (name, engine, player) in boards() {
        let started = Instant::now();
        let list = engine.try_legal_priority_actions(player).unwrap();
        let listed = started.elapsed();
        let before = serde_json::to_string(&engine.state).unwrap();
        let started = Instant::now();
        let mut slowest = Duration::ZERO;
        // A long list is sampled evenly.
        let every = list.len().div_ceil(60);
        let (mut stated, mut distinct) = (0, 0);
        for action in list.iter().step_by(every) {
            let Some(source) = action.card_instance_id.as_deref() else {
                continue;
            };
            let siblings = list
                .iter()
                .filter(|other| {
                    other.card_instance_id == action.card_instance_id && other.kind == action.kind
                })
                .collect::<Vec<_>>();
            let selection = statement(action, &siblings);
            let agreeing = |first: bool| {
                engine
                    .legal_priority_actions_agreeing(player, source, &selection, first)
                    .unwrap()
            };
            let one = Instant::now();
            let found = agreeing(true);
            slowest = slowest.max(one.elapsed());
            stated += 1;
            match found.first() {
                // The action found is one of the list, not one like it.
                Some(found) if list.iter().any(|other| unnamed(other) == unnamed(found)) => {
                    distinct += usize::from(unnamed(found) == unnamed(action));
                }
                found => refused.push(format!(
                    "{name}: {} stated as {selection:?} gives {found:?}; without stopping at the first {:?}; listed as {action:?}",
                    action.id,
                    agreeing(false),
                )),
            }
        }
        assert_eq!(before, serde_json::to_string(&engine.state).unwrap());
        eprintln!(
            "[submission] {name}: list of {} in {listed:?}; {stated} stated in {:?}, slowest {slowest:?}, {distinct} the very action",
            list.len(),
            started.elapsed(),
        );
    }
    assert!(
        refused.is_empty(),
        "{} refused:\n{}",
        refused.len(),
        refused.join("\n")
    );
}

/// `modal_board`'s first modal spell with an X, and one of its actions.
fn modal_action(engine: &GameEngine) -> LegalAction {
    engine
        .try_legal_priority_actions(0)
        .unwrap()
        .into_iter()
        .filter(|action| action.decisions.contains_key("xValue"))
        .max_by_key(|action| action.decisions["xValue"].as_i64())
        .expect("a spell with an X is castable")
}

fn refusal(engine: &GameEngine, source: &str, selection: &ActionSelection) -> &'static str {
    let found = engine
        .legal_priority_actions_agreeing(0, source, selection, true)
        .unwrap();
    assert!(found.is_empty(), "{selection:?} is accepted");
    engine
        .selection_refusal(&engine.discovery(), 0, source, selection)
        .unwrap()
        .name()
}

#[test]
fn an_announced_x_is_checked_against_its_bounds() {
    let engine = modal_board();
    let action = modal_action(&engine);
    let source = action.card_instance_id.clone().unwrap();
    let at = |x: Value| ActionSelection {
        decisions: BTreeMap::from([("xValue".to_string(), x)]),
        ..ActionSelection::default()
    };
    let highest = action.decisions["xValue"].as_i64().unwrap();
    for x in 0..=highest {
        let found = engine
            .legal_priority_actions_agreeing(0, &source, &at(Value::from(x)), true)
            .unwrap();
        assert_eq!(found[0].decisions["xValue"], Value::from(x));
    }
    for wrong in [highest + 1, i64::MAX, -1] {
        assert_eq!(
            refusal(&engine, &source, &at(Value::from(wrong))),
            "illegalNumber"
        );
    }
}

#[test]
fn a_minimum_above_zero_refuses_zero() {
    let walker = compiled(
        "Exact Spell",
        "Sorcery",
        "{X}{R}",
        "X can't be 0.\nExact Spell deals X damage to target player.",
        None,
    );
    let mut engine = empty_engine();
    engine.state.players[0].hand = vec![card_instance("player-0", &walker, 1)];
    engine.state.players[0].battlefield = (2..6)
        .map(|index| card_instance("player-0", &mountain(), index))
        .collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    let list = engine.try_legal_priority_actions(0).unwrap();
    let listed = list
        .iter()
        .filter_map(|action| action.decisions.get("xValue")?.as_i64())
        .collect::<BTreeSet<_>>();
    for x in 0..=6 {
        let selection = ActionSelection {
            decisions: BTreeMap::from([("xValue".to_string(), Value::from(x))]),
            ..ActionSelection::default()
        };
        let found = engine
            .legal_priority_actions_agreeing(0, "player-0:Exact Spell:1", &selection, true)
            .unwrap();
        assert_eq!(
            !found.is_empty(),
            listed.contains(&x),
            "X={x} of {listed:?}"
        );
    }
    assert!(listed.contains(&3) && !listed.contains(&4), "{listed:?}");
}

#[test]
fn wrong_modes_targets_timing_and_mana_are_refused() {
    let engine = modal_board();
    let action = modal_action(&engine);
    let source = action.card_instance_id.clone().unwrap();
    let modes = |modes: &[&str]| ActionSelection {
        modes: Some(modes.iter().map(ToString::to_string).collect()),
        ..ActionSelection::default()
    };
    assert_eq!(
        refusal(&engine, &source, &modes(&["no mode"])),
        "illegalModes"
    );
    assert_eq!(refusal(&engine, &source, &modes(&[])), "illegalModes");

    let mut engine = bolt_board();
    let bolt = "player-0:Bolt:1";
    let target = |id: &str| ActionSelection {
        target_ids: BTreeSet::from([id.to_string()]),
        ..ActionSelection::default()
    };
    let hit = engine
        .legal_priority_actions_agreeing(0, bolt, &target("player-1"), true)
        .unwrap();
    assert_eq!(hit.len(), 1);
    assert_eq!(refusal(&engine, bolt, &target("nobody")), "illegalTargets");
    let zone = ActionSelection {
        decisions: BTreeMap::from([("castSourceZone".to_string(), "graveyard".into())]),
        ..ActionSelection::default()
    };
    assert_eq!(refusal(&engine, bolt, &zone), "illegalChoice");
    // Another player's hidden card and an unknown object read the same.
    for hidden in ["player-1:Bolt:9", "no such card"] {
        assert_eq!(
            refusal(&engine, hidden, &target("player-1")),
            "noLegalAction"
        );
    }
    engine.state.players[0].battlefield.clear();
    assert_eq!(refusal(&engine, bolt, &target("player-1")), "noLegalAction");
}

/// Submits by script, then passes. The other player passes from its lists.
#[derive(Default)]
struct Submitter {
    script: Vec<PriorityProposal>,
    submitted: bool,
    refusals: Vec<&'static str>,
    rounds: usize,
}

impl DecisionProvider for Submitter {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        let submitted = std::mem::take(&mut self.submitted);
        Ok(request
            .options
            .iter()
            .position(|action| (action.kind == ActionKind::PassPriority) != submitted)
            // Refused to the end: only the pass is left.
            .unwrap_or(0))
    }

    fn proposes_priority_actions(&self, player_id: &str) -> bool {
        player_id == "player-0"
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        player_id == "player-0"
    }

    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.rounds += 1;
        self.refusals
            .extend(request.refusal.map(ProposalRefusal::name));
        if self.script.is_empty() {
            self.submitted = false;
            return Ok(PriorityProposal::Pass);
        }
        let proposal = self.script.remove(0);
        self.submitted = matches!(proposal, PriorityProposal::Submit(..));
        Ok(proposal)
    }
}

fn play(script: Vec<PriorityProposal>) -> (Submitter, usize, [i32; 2]) {
    let mut engine = bolt_board();
    let mut player = Submitter {
        script,
        ..Submitter::default()
    };
    let before = full_legal_priority_computations();
    engine.run_priority_window(&mut player).unwrap();
    let life = [engine.state.players[0].life, engine.state.players[1].life];
    (player, full_legal_priority_computations() - before, life)
}

fn bolt_at(target: &str) -> PriorityProposal {
    PriorityProposal::Submit(
        "player-0:Bolt:1".to_string(),
        Box::new(ActionSelection {
            target_ids: BTreeSet::from([target.to_string()]),
            ..ActionSelection::default()
        }),
    )
}

#[test]
fn a_submitted_action_is_applied_and_nothing_is_listed() {
    let (player, lists, life) = play(vec![bolt_at("nobody"), bolt_at("player-1")]);
    assert_eq!(player.refusals, ["illegalTargets"]);
    assert_eq!(life, [20, 17]);
    // Only the other player's lists: over the Bolt, then the empty stack.
    assert_eq!(lists, 2);
}

#[test]
fn a_submitter_that_settles_on_nothing_passes() {
    for script in [
        vec![bolt_at("nobody"); 200],
        vec![PriorityProposal::Malformed; 200],
    ] {
        let (player, lists, life) = play(script);
        assert_eq!((lists, life), (1, [20, 20]));
        assert!(player.rounds <= 130, "{} rounds", player.rounds);
    }
}

#[test]
fn a_player_has_something_to_play_exactly_when_its_list_does() {
    let mut all = boards();
    let mut without_mana = bolt_board();
    without_mana.state.players[0].battlefield.clear();
    all.push(("no mana".to_string(), without_mana, 0));
    all.push(("one bolt".to_string(), bolt_board(), 0));
    for (name, engine, player) in all {
        let listed = engine
            .try_legal_priority_actions(player)
            .unwrap()
            .iter()
            .any(|action| {
                action.kind != ActionKind::PassPriority
                    && action.decisions.get("manaAbility") != Some(&Value::Bool(true))
            });
        let started = Instant::now();
        assert_eq!(
            engine
                .has_priority_action(&engine.discovery(), player)
                .unwrap(),
            listed,
            "{name}"
        );
        eprintln!(
            "[submission] {name}: playable={listed} in {:?}",
            started.elapsed()
        );
    }
}

/// Casts one free creature again and again by submitting it, until the engine
/// offers to shortcut the loop; it then repeats it, or goes on by hand.
#[derive(Default)]
struct SubmittingLooper {
    accepts: bool,
    /// Whether the other player keeps the breakpoints it is offered.
    watches: bool,
    submitted: bool,
    offers: usize,
    casts: usize,
}

const LION: &str = "player-0:Whitemane Lion:1";

impl DecisionProvider for SubmittingLooper {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::Priority {
            // The first choice of breakpoints keeps them all, the last none.
            let keeps_none = !self.watches && request.id.starts_with("loop-shortcut:breakpoints:");
            return Ok(if keeps_none {
                request.options.len() - 1
            } else {
                0
            });
        }
        let submitted = std::mem::take(&mut self.submitted);
        let offer = request
            .options
            .iter()
            .position(|action| action.kind == ActionKind::ProposeLoopShortcut);
        self.offers += usize::from(offer.is_some());
        let pass = |action: &LegalAction| action.kind == ActionKind::PassPriority;
        let index = match offer.filter(|_| self.accepts) {
            Some(offer) => offer,
            None => request
                .options
                .iter()
                .position(|action| pass(action) != (submitted && offer.is_none()))
                .unwrap_or(0),
        };
        self.casts += usize::from(submitted && offer.is_none());
        Ok(index)
    }

    /// The iterations of a shortcut, and the legacy repetition count.
    fn choose_number(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        Ok(5)
    }

    fn proposes_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn submits_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.submitted = request.decision.player_id == "player-0"
            && state.stack.is_empty()
            && (self.offers == 0 || (self.accepts && self.offers < 2));
        Ok(if self.submitted {
            PriorityProposal::Submit(LION.to_string(), Box::default())
        } else {
            PriorityProposal::Pass
        })
    }
}

#[test]
fn a_loop_of_submissions_is_offered_and_replayed_without_a_list() {
    for (accepts, watches) in [(false, false), (true, false), (true, true)] {
        let mut engine = lion_loop_board();
        let mut looper = SubmittingLooper {
            accepts,
            watches,
            ..SubmittingLooper::default()
        };
        let before = full_legal_priority_computations();
        engine.run_priority_window(&mut looper).unwrap();
        assert!(looper.offers > 0, "{} casts without an offer", looper.casts);
        assert!(looper.casts <= 4 + 2, "{} casts", looper.casts);
        // Only a player that asks to be stopped by a new option needs its
        // options: once when it accepts, to know which are new.
        let listed = full_legal_priority_computations() - before;
        assert!(
            listed == 0 || (watches && listed <= looper.offers),
            "{listed} full lists, accepts {accepts}, watches {watches}"
        );
        let performed = engine
            .state
            .events
            .iter()
            .find(|event| event.kind == "loopShortcutCompleted")
            .map(|event| event.detail["performedIterations"].clone());
        assert_eq!(performed, accepts.then(|| json!(5)));
    }
}

/// Prints, for each recorded state, how long it takes to know whether the
/// player can act, and to look at each of its cards once: castable, or one of
/// its abilities activatable, at its lowest numbers.
#[test]
fn proof_cost_per_source() {
    for (name, engine, player) in recorded_states() {
        let started = Instant::now();
        let acts = engine
            .has_priority_action(&engine.discovery(), player)
            .unwrap();
        eprintln!("[proof] {name}: can act={acts} in {:?}", started.elapsed());
        let seat = &engine.state.players[player];
        let discovery = engine.discovery();
        let pass = Instant::now();
        for card in seat.hand.iter().chain(&seat.battlefield) {
            let worlds = mana_postcost_ordered::projected_mana_worlds();
            let started = Instant::now();
            let found = engine
                .discovered_actions_agreeing(
                    &discovery,
                    player,
                    &card.instance_id,
                    &ActionSelection::default(),
                    true,
                )
                .unwrap();
            eprintln!(
                "[proof] {name}: {} playable={} in {:?}, {} mana worlds",
                card.definition.name,
                !found.is_empty(),
                started.elapsed(),
                mana_postcost_ordered::projected_mana_worlds() - worlds
            );
        }
        eprintln!("[proof] {name}: every card in {:?}", pass.elapsed());
    }
}

#[test]
fn an_x_declared_by_an_alternative_cost_is_accepted_as_announced() {
    let red = |name: &str, cost: &str| compiled(name, "Creature", cost, "", Some(("1", "1")));
    let shoal = |colour: &str, mana: &str, effect: &str| {
        let text = format!(
            "You may exile a {colour} card with mana value X from your hand rather than pay this spell's mana cost.\n{effect}"
        );
        compiled("Shoal", "Instant", mana, &text, None)
    };
    for (spell, lands) in [
        (
            shoal(
                "red",
                "{X}{R}{R}",
                "Target creature gets +X/+0 until end of turn.",
            ),
            0,
        ),
        (
            shoal(
                "red",
                "{X}{R}{R}",
                "Target creature gets +X/+0 until end of turn.",
            ),
            3,
        ),
        (shoal("red", "{X}{W}{W}", "You gain X life."), 0),
    ] {
        let mut engine = empty_engine();
        engine.state.players[0].hand = [spell, red("Twelve", "{10}{R}{R}"), red("Three", "{2}{R}")]
            .iter()
            .zip(1..)
            .map(|(card, index)| card_instance("player-0", card, index))
            .collect();
        engine.state.players[0].battlefield = (10..10 + lands)
            .map(|index| card_instance("player-0", &mountain(), index))
            .collect();
        engine.state.players[0].battlefield.push(card_instance(
            "player-0",
            &red("Bear", "{1}{R}"),
            20,
        ));
        engine.admit_explicit_test_fixture_objects().unwrap();
        let source = "player-0:Shoal:1";
        // Announced, each X finds exactly the ways the full list has for it.
        let ways = |actions: Vec<LegalAction>| {
            actions
                .into_iter()
                .filter(|action| action.card_instance_id.as_deref() == Some(source))
                .map(|action| {
                    let of = |id: &str| action.decisions.get(id).cloned().unwrap_or(Value::Null);
                    let way = [of("xValue"), of("alternativeExileCard")];
                    format!("{way:?} {:?}", action.targets)
                })
                .collect::<BTreeSet<_>>()
        };
        let listed = ways(engine.try_legal_priority_actions(0).unwrap());
        let mut stated = BTreeSet::new();
        for x in 0..=13 {
            let selection = ActionSelection {
                decisions: BTreeMap::from([("xValue".to_string(), Value::from(x))]),
                ..ActionSelection::default()
            };
            let one = engine
                .legal_priority_actions_agreeing(0, source, &selection, true)
                .unwrap();
            let all = ways(
                engine
                    .legal_priority_actions_agreeing(0, source, &selection, false)
                    .unwrap(),
            );
            assert_eq!(one.is_empty(), all.is_empty(), "X={x}");
            let payable = x <= lands - 2; // {X} and two more
            assert_eq!(!all.is_empty(), payable || [3, 12].contains(&x), "X={x}");
            stated.extend(all);
        }
        assert_eq!(stated, listed);
    }
}
