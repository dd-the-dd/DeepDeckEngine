//! Played from real Oracle text: amounts read from one player's turn (CR
//! 601.2i, 701.9, 404.2), the colors of a commander's color identity (CR
//! 903.4) and targets in the graveyard of a targeted player (CR 115.1).
use super::lot1c_play_support::*;
use super::*;

const CUT_A_DEAL: &str =
    "Each opponent draws a card, then you draw a card for each opponent who drew a card this way.";
const SURGE: &str = "Paradox \u{2014} Draw a card for each spell you've cast this turn from anywhere other than your hand.";
const STITCHER: &str = "When this creature enters, create a 2/2 blue and black Zombie Rogue creature token, then put two +1/+1 counters on that token for each spell you've cast this turn other than the first.";
const WAR_ROOM: &str = "{T}: Add {C}.\n{3}, {T}, Pay life equal to the number of colors in your commanders' color identity: Draw a card.";
const SALVAGE: &str =
    "Draw cards equal to the number of cards target opponent discarded this turn.";
const SANITY: &str = "Enchant player\nAt the beginning of each end step, enchanted player mills X cards, where X is the number of cards put into their graveyard from anywhere this turn.";
const SUFFER: &str = "Exile X target cards from target player's graveyard. For each card exiled this way, that player loses 1 life and you gain 1 life.";
const RESTORATION: &str = "Put any number of target artifact cards from target player's graveyard on top of their library in any order.";

fn at_player(action: &LegalAction, player: &str) -> bool {
    action
        .targets
        .values()
        .any(|target| matches!(target, TargetRef::Player { player_id } if player_id == player))
}

/// Whether the cast announces X = `value`.
fn announces(action: &LegalAction, value: i64) -> bool {
    action.decisions.get("xValue").and_then(Value::as_i64) == Some(value)
}

/// Answers the target slot a cast stages (CR 601.2c) with `wanted`, and
/// records the cards each staged choice offered.
struct StagedCards {
    wanted: Vec<String>,
    offered: Vec<Vec<String>>,
}

impl StagedCards {
    fn new(wanted: &[&str]) -> Self {
        Self {
            wanted: wanted.iter().map(|id| (*id).to_string()).collect(),
            offered: Vec::new(),
        }
    }
}

impl DecisionProvider for StagedCards {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        EmeritusDecisionProvider.choose(state, request)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        if !request.id.starts_with("castingTargets:") {
            return EmeritusDecisionProvider.choose_card_instance_ids(state, request);
        }
        let Some(DecisionChoice::CardSelection {
            candidate_card_instance_ids,
            ..
        }) = &request.choice
        else {
            panic!("a staged slot asks for a card selection: {request:?}");
        };
        let mut offered = candidate_card_instance_ids.clone();
        offered.sort_unstable();
        self.offered.push(offered);
        Ok(self.wanted.clone())
    }
}

#[test]
fn only_spells_cast_from_outside_the_hand_are_drawn_for() {
    for (from_graveyard, drawn) in [(0, 0), (1, 1), (2, 2)] {
        let mut engine = table(6);
        for index in 0..from_graveyard {
            let spell = compiled(
                &format!("echo-{index}"),
                "Sorcery",
                "{1}",
                None,
                "You gain 1 life.\nFlashback {1}",
            );
            engine.state.players[0].graveyard.push(card_of(spell, 0));
        }
        let plain = compiled("plain", "Sorcery", "{1}", None, "You gain 1 life.");
        let surge = compiled("surge", "Instant", "{1}{U}", None, SURGE);
        engine.state.players[0].hand = vec![card_of(plain, 0), card_of(surge, 0)];
        play(&mut engine, 0, "plain", is_cast);
        for index in 0..from_graveyard {
            play(&mut engine, 0, &format!("echo-{index}"), is_cast);
        }
        play(&mut engine, 0, "surge", is_cast);
        assert_eq!(engine.state.players[0].hand.len(), drawn);
    }
}

#[test]
fn the_token_grows_for_every_spell_but_the_first() {
    for (earlier, counters) in [(0, 0), (1, 2), (2, 4)] {
        let mut engine = table(6);
        for index in 0..earlier {
            let spell = compiled(
                &format!("plain-{index}"),
                "Sorcery",
                "{1}",
                None,
                "You gain 1 life.",
            );
            engine.state.players[0].hand.push(card_of(spell, 0));
        }
        let stitcher = compiled(
            "stitcher",
            "Creature \u{2014} Human Warlock",
            "{3}{U}",
            Some(("3", "2")),
            STITCHER,
        );
        engine.state.players[0].hand.push(card_of(stitcher, 0));
        for index in 0..earlier {
            play(&mut engine, 0, &format!("plain-{index}"), is_cast);
        }
        play(&mut engine, 0, "stitcher", is_cast);
        engine
            .check_state_based_actions_with_provider(Some(&mut EmeritusDecisionProvider))
            .expect("the entry trigger is placed");
        settle(&mut engine, &mut EmeritusDecisionProvider);
        let token = engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.definition.is_token)
            .expect("the token was created");
        assert_eq!(
            token.counters.get("+1/+1").copied().unwrap_or(0),
            counters,
            "{earlier} earlier spells"
        );
    }
}

#[test]
fn the_life_paid_is_the_number_of_commander_colors() {
    for (cost, paid) in [("{2}", 0), ("{W}{U}", 2), ("{W}{U}{B}{R}{G}", 5)] {
        let mut engine = table(3);
        let room = compiled("room", "Land", "", None, WAR_ROOM);
        engine.state.players[0].battlefield = vec![card_of(room, 0)];
        let mut commander = test_definition("general", "Legendary Creature \u{2014} Knight");
        commander.is_commander = true;
        commander.mana_cost = cost.to_string();
        engine.state.players[0].command_zone = vec![card_of(commander, 0)];
        play(&mut engine, 0, "room", is_activation);
        assert_eq!(engine.state.players[0].life, 20 - paid, "{cost}");
        assert_eq!(engine.state.players[0].hand.len(), 1);
    }
}

#[test]
fn the_cards_the_target_opponent_discarded_are_counted() {
    for (held, drawn) in [(0, 0), (1, 1), (3, 2)] {
        let mut engine = table(4);
        let rot = compiled(
            "rot",
            "Sorcery",
            "{1}",
            None,
            "Target player discards two cards.",
        );
        let salvage = compiled("salvage", "Instant", "{U/B}", None, SALVAGE);
        engine.state.players[0].hand = vec![card_of(rot, 0), card_of(salvage, 0)];
        engine.state.players[1].hand = vanilla("held", "Instant", 1, held);
        play(&mut engine, 0, "rot", |action| {
            is_cast(action) && at_player(action, "player-1")
        });
        play(&mut engine, 0, "salvage", is_cast);
        assert_eq!(engine.state.players[0].hand.len(), drawn, "{held} held");
    }
}

#[test]
fn the_enchanted_player_mills_as_many_cards_again() {
    for (milled, total) in [(0, 0), (2, 4)] {
        let mut engine = table(0);
        let mut aura = card_of(
            compiled(
                "sanity",
                "Enchantment \u{2014} Aura Curse",
                "{2}{U}",
                None,
                SANITY,
            ),
            0,
        );
        aura.attached_to = Some("player-1".to_string());
        engine.state.players[0].battlefield = vec![aura];
        admit(&mut engine);
        engine.mill_cards("player-0", 1, None).expect("a mill");
        if milled > 0 {
            engine.mill_cards("player-1", milled, None).expect("a mill");
        }
        engine.enqueue_step_triggers("endStep");
        settle(&mut engine, &mut EmeritusDecisionProvider);
        assert_eq!(engine.state.players[1].graveyard.len(), total);
        assert_eq!(engine.state.players[0].graveyard.len(), 1);
    }
}

#[test]
fn each_card_exiled_from_the_targeted_graveyard_drains_its_player() {
    let mut engine = table(1);
    let suffer = compiled("suffer", "Instant", "{X}{B}", None, SUFFER);
    engine.state.players[0].hand = vec![card_of(suffer, 0)];
    engine.state.players[0].graveyard = vanilla("mine", "Instant", 0, 2);
    engine.state.players[1].graveyard = vanilla("theirs", "Instant", 1, 3);
    admit(&mut engine);
    // Three targets exist in the second player's graveyard only.
    let offered = offers(&engine, 0, "suffer");
    let mut three = offered
        .iter()
        .filter(|action| is_cast(action) && announces(action, 3))
        .peekable();
    assert!(three.peek().is_some());
    assert!(three.all(|action| at_player(action, "player-1")));
    let mut provider = StagedCards::new(&["theirs-0", "theirs-2"]);
    act(
        &mut engine,
        0,
        "suffer",
        |action| is_cast(action) && at_player(action, "player-1") && announces(action, 2),
        &mut provider,
    );
    settle(&mut engine, &mut provider);
    // The choice offers the cards of the targeted player's graveyard alone.
    assert_eq!(provider.offered, [["theirs-0", "theirs-1", "theirs-2"]]);
    assert_eq!(ids(&engine.state.players[1].graveyard), ["theirs-1"]);
    assert_eq!(
        ids(&engine.state.players[1].exile),
        ["theirs-0", "theirs-2"]
    );
    assert_eq!(engine.state.players[0].exile.len(), 0);
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 22);
}

#[test]
fn the_chosen_artifact_cards_go_on_top_of_their_owners_library() {
    let mut engine = table(1);
    let restoration = compiled("restoration", "Sorcery", "{U}", None, RESTORATION);
    engine.state.players[0].hand = vec![card_of(restoration, 0)];
    engine.state.players[0].graveyard = vanilla("mine", "Artifact", 0, 1);
    engine.state.players[1].graveyard = vanilla("relic", "Artifact", 1, 3);
    engine.state.players[1]
        .graveyard
        .extend(vanilla("bear", "Creature \u{2014} Bear", 1, 1));
    let before = engine.state.players[1].library.len();
    let mut provider = StagedCards::new(&["relic-0", "relic-1"]);
    act(
        &mut engine,
        0,
        "restoration",
        |action| is_cast(action) && at_player(action, "player-1"),
        &mut provider,
    );
    settle(&mut engine, &mut provider);
    // Neither the creature card nor the other player's artifact is offered.
    assert_eq!(provider.offered, [["relic-0", "relic-1", "relic-2"]]);
    let library = &engine.state.players[1].library;
    assert_eq!(library.len(), before + 2);
    assert_eq!(ids(&library[before..]), ["relic-0", "relic-1"]);
    assert_eq!(
        ids(&engine.state.players[1].graveyard),
        ["bear-0", "relic-2"]
    );
}

#[test]
fn only_the_opponents_who_drew_are_counted() {
    // The second opponent has no card to draw (CR 121.4).
    let deal = compiled("deal", "Sorcery", "{2}{W}", None, CUT_A_DEAL);
    let mut engine = test_engine(3);
    for player in &mut engine.state.players {
        player.hand.clear();
        player.library.clear();
    }
    let pool = table(3).state.players[0].mana_pool.clone();
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = pool;
    engine.state.players[0].hand = vec![card_of(deal, 0)];
    engine.state.players[0].library = vanilla("mine", "Artifact", 0, 4);
    engine.state.players[1].library = vanilla("theirs", "Artifact", 1, 4);
    play(&mut engine, 0, "deal", is_cast);
    assert_eq!(engine.state.players[1].hand.len(), 1);
    assert!(engine.state.players[2].hand.is_empty());
    assert_eq!(ids(&engine.state.players[0].hand), vec!["mine-3"]);
}
