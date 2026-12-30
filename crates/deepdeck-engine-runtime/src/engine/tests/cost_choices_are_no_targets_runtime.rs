//! The objects chosen for a cost are choices, never targets (CR 115.10a,
//! 601.2b): the spell or ability on the stack does not carry them, so its
//! resolution never asks them for a target's identity.
use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};

const MENTOR: &str = "As an additional cost to cast this spell, behold a Merfolk or pay {2}. (To behold a Merfolk, choose a Merfolk you control or reveal a Merfolk card from your hand.)\nWhen this creature enters, create a 1/1 white and blue Merfolk creature token.";
const BEHOLD_THEN_DESTROY: &str = "As an additional cost to cast this spell, you may behold a Merfolk.\nDestroy target artifact. If a Merfolk was beheld, create a Treasure token.";

fn card(id: &str, type_line: &str, text: &str, owner: &str) -> CardInstance {
    let creature = type_line.contains("Creature");
    let definition = compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: creature.then(|| "2".to_string()),
        toughness: creature.then(|| "2".to_string()),
        oracle: OracleCardParseRequest {
            card_name: id.into(),
            type_line: type_line.into(),
            mana_cost: (!type_line.contains("Land")).then(|| "{0}".to_string()),
            oracle_text: (!text.is_empty()).then(|| text.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{id} compiles: {error:?}"))
    .card;
    let mut card = test_instance(id, definition, owner);
    card.summoning_sick = false;
    card
}

/// Two of every object the costs below choose among, on the battlefield, in
/// hand and in the graveyard; an artifact of the opponent to target.
fn board(played: CardInstance, from_hand: bool) -> GameEngine {
    let mine = |id: &str, type_line: &str| card(id, type_line, "", "player-0");
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = floating_mana(&["G"]);
    engine.state.players[0].battlefield = vec![
        mine("merfolk-1", "Creature \u{2014} Merfolk"),
        mine("merfolk-2", "Creature \u{2014} Merfolk"),
        mine("land-1", "Land"),
    ];
    engine.state.players[0].hand = vec![
        mine("hand-1", "Creature \u{2014} Merfolk"),
        mine("hand-2", "Creature \u{2014} Merfolk"),
    ];
    engine.state.players[0].graveyard = vec![
        mine("grave-1", "Creature \u{2014} Merfolk"),
        mine("grave-2", "Creature \u{2014} Merfolk"),
    ];
    engine.state.players[1].battlefield = vec![card("relic", "Artifact", "", "player-1")];
    if from_hand {
        engine.state.players[0].hand.push(played);
    } else {
        engine.state.players[0].battlefield.push(played);
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn plays(engine: &GameEngine, id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            matches!(
                action.kind,
                ActionKind::CastSpell | ActionKind::ActivateAbility
            ) && action.card_instance_id.as_deref() == Some(id)
        })
        .collect()
}

fn play(engine: &mut GameEngine, action: &LegalAction) {
    engine
        .apply_priority_action(action, &mut EmeritusDecisionProvider)
        .unwrap_or_else(|error| panic!("{} is played: {error:?}", action.label));
}

fn resolve_everything(engine: &mut GameEngine) {
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the stack resolves");
    }
}

fn controls(engine: &GameEngine, player: usize, id: &str) -> bool {
    engine.state.players[player]
        .battlefield
        .iter()
        .any(|permanent| permanent.instance_id == id)
}

fn names(action: &LegalAction, id: &str) -> bool {
    action.targets.values().any(|target| {
        matches!(target, TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id }
            if instance_id == id)
    })
}

fn mentor_board() -> GameEngine {
    board(
        card(
            "mentor",
            "Creature \u{2014} Merfolk Wizard",
            MENTOR,
            "player-0",
        ),
        true,
    )
}

fn casting_that_names(engine: &GameEngine, played: &str, id: &str) -> LegalAction {
    plays(engine, played)
        .into_iter()
        .find(|action| names(action, id))
        .unwrap_or_else(|| panic!("{played} can behold {id}"))
}

#[test]
fn a_spell_that_beheld_a_permanent_resolves() {
    let mut engine = mentor_board();
    let action = casting_that_names(&engine, "mentor", "merfolk-1");
    play(&mut engine, &action);
    assert!(engine.state.stack[0].targets.is_empty());
    resolve_everything(&mut engine);
    assert!(controls(&engine, 0, "mentor"));
    // The three printed permanents, the Mentor and its token.
    assert_eq!(engine.state.players[0].battlefield.len(), 5);
    assert!(controls(&engine, 0, "merfolk-1"));
}

#[test]
fn a_spell_that_beheld_a_card_in_hand_resolves() {
    let mut engine = mentor_board();
    let action = casting_that_names(&engine, "mentor", "hand-1");
    play(&mut engine, &action);
    assert!(engine.state.stack[0].targets.is_empty());
    resolve_everything(&mut engine);
    assert!(controls(&engine, 0, "mentor"));
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "hand-1")
    );
}

#[test]
fn the_spell_resolves_after_the_beheld_permanent_left() {
    let mut engine = mentor_board();
    let action = casting_that_names(&engine, "mentor", "merfolk-1");
    play(&mut engine, &action);
    engine.state.players[0]
        .battlefield
        .retain(|permanent| permanent.instance_id != "merfolk-1");
    resolve_everything(&mut engine);
    assert!(controls(&engine, 0, "mentor"));
}

/// The spell's one target left: it does nothing (CR 608.2b), although the
/// permanent it beheld is still there. With its target, it reads the cost.
#[test]
fn a_beheld_permanent_does_not_stand_in_for_the_target() {
    for target_left in [false, true] {
        let mut engine = board(
            card("riddance", "Instant", BEHOLD_THEN_DESTROY, "player-0"),
            true,
        );
        let action = casting_that_names(&engine, "riddance", "merfolk-1");
        play(&mut engine, &action);
        assert_eq!(engine.state.stack[0].targets.len(), 1);
        if target_left {
            engine.state.players[1].battlefield.clear();
        }
        resolve_everything(&mut engine);
        assert!(!controls(&engine, 1, "relic"));
        let treasures = engine.state.players[0].battlefield.len() - 3;
        assert_eq!(treasures, usize::from(!target_left));
    }
}

/// Every way to pay each cost: the object on the stack carries no target,
/// and it resolves.
fn assert_every_payment_resolves(type_line: &str, text: &str, from_hand: bool) {
    let of = || board(card("played", type_line, text, "player-0"), from_hand);
    let offered = plays(&of(), "played");
    assert!(!offered.is_empty(), "{text}");
    assert!(
        offered.iter().any(|action| !action.targets.is_empty()),
        "{text}: a payment chooses an object"
    );
    for action in offered {
        let mut engine = of();
        play(&mut engine, &action);
        let object = engine
            .state
            .stack
            .iter()
            .find(|object| object.card.instance_id == "played")
            .unwrap_or_else(|| panic!("{text}: on the stack"));
        assert!(object.targets.is_empty(), "{text}: {:?}", object.targets);
        resolve_everything(&mut engine);
    }
}

#[test]
fn no_additional_cost_leaves_a_target_on_the_spell() {
    for cost in [
        "behold a Merfolk or pay {2}",
        "you may behold a Merfolk",
        "sacrifice a creature",
        "sacrifice two creatures",
        "sacrifice X creatures",
        "discard a card",
        "discard a card or pay 3 life",
        "exile a creature card from your graveyard",
        "exile X cards from your graveyard",
        "reveal a creature card from your hand",
        "you may reveal a Merfolk card from your hand",
        "return a land you control to its owner's hand",
        "tap any number of untapped creatures you control",
        "you may blight 1",
        "blight 2 or pay {1}",
    ] {
        let text = format!("As an additional cost to cast this spell, {cost}.\nYou gain 1 life.");
        assert_every_payment_resolves("Sorcery", &text, true);
    }
}

#[test]
fn no_keyword_cost_leaves_a_target_on_the_spell() {
    for cost in [
        "Sacrifice a creature",
        "Discard a card",
        "{G}, Sacrifice a land",
    ] {
        let text = format!("Kicker\u{2014}{cost}.\nYou gain 1 life.");
        assert_every_payment_resolves("Sorcery", &text, true);
    }
}

#[test]
fn no_activation_cost_leaves_a_target_on_the_ability() {
    for cost in [
        "Sacrifice a creature",
        "Discard a card",
        "Exile a creature card from your graveyard",
        "Return a land you control to its owner's hand",
        "Reveal a creature card from your hand",
        "Tap an untapped creature you control",
        "Tap two untapped creatures you control",
    ] {
        let text = format!("{cost}: You gain 1 life.");
        assert_every_payment_resolves("Artifact", &text, false);
    }
}
