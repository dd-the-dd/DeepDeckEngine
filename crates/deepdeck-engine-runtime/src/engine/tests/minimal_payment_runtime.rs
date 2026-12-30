//! Automatic payment taps no source the cost does not need, whatever comes
//! first on the battlefield.
use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};

pub(super) fn card(
    id: &str,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    text: &str,
) -> CardInstance {
    let definition = compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: type_line.contains("Creature").then(|| "1".to_string()),
        toughness: type_line.contains("Creature").then(|| "1".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_string()),
            oracle_text: (!text.is_empty()).then(|| text.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles")
    .card;
    test_instance(id, definition, "player-0")
}

pub(super) fn overgrown_tomb(id: &str) -> CardInstance {
    card(
        id,
        "Overgrown Tomb",
        "Land \u{2014} Swamp Forest",
        "",
        "({T}: Add {B} or {G}.)\nAs this land enters, you may pay 2 life. If you don't, it enters tapped.",
    )
}

/// A Cavern of Souls that entered naming `named`.
pub(super) fn cavern(id: &str, named: &str) -> CardInstance {
    let mut cavern = card(
        id,
        "Cavern of Souls",
        "Land",
        "",
        "As this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
    );
    cavern.definition.rules.push(json!({
        "kind": "storedDecisionValue",
        "decisionId": "chosenCreatureType",
        "value": named,
    }));
    cavern
}

pub(super) fn forest(id: &str) -> CardInstance {
    card(
        id,
        "Forest",
        "Basic Land \u{2014} Forest",
        "",
        "({T}: Add {G}.)",
    )
}

pub(super) fn elf(mana_cost: &str) -> CardInstance {
    card(
        "elf",
        "Test Elf",
        "Creature \u{2014} Elf Druid",
        mana_cost,
        "",
    )
}

pub(super) fn main_phase(battlefield: Vec<CardInstance>, hand: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = hand;
    engine.state.players[1].battlefield.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

pub(super) fn cast(engine: &GameEngine) -> LegalAction {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("elf")
        })
        .expect("the creature can be cast")
}

pub(super) fn tapped(engine: &GameEngine) -> Vec<&str> {
    engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| permanent.tapped)
        .map(|permanent| permanent.instance_id.as_str())
        .collect()
}

/// A Cavern of Souls puts every payment on the ordered search, which took
/// the Overgrown Tomb's {B}, then the Cavern, then the Forest for one {G}.
#[test]
fn one_green_mana_taps_one_land_beside_a_cavern_of_souls() {
    let lands = || {
        vec![
            overgrown_tomb("tomb"),
            cavern("cavern", "Elf"),
            forest("forest"),
        ]
    };
    for turned in 0..3 {
        let mut battlefield = lands();
        battlefield.rotate_left(turned);
        let mut engine = main_phase(battlefield, vec![elf("{G}")]);
        let action = cast(&engine);
        assert_eq!(action.payment_sources.len(), 1, "{:?}", action.decisions);
        engine
            .apply_priority_action(&action, &mut EmeritusDecisionProvider)
            .expect("the creature is cast");
        assert_eq!(tapped(&engine).len(), 1);
        assert!(engine.state.players[0].mana_pool.is_empty());
    }
}

/// Two mana take two lands of the four.
#[test]
fn two_mana_tap_two_lands_beside_a_cavern_of_souls() {
    let mut engine = main_phase(
        vec![
            overgrown_tomb("tomb"),
            overgrown_tomb("tomb-2"),
            cavern("cavern", "Goblin"),
            forest("forest"),
        ],
        vec![elf("{1}{G}")],
    );
    let action = cast(&engine);
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert_eq!(tapped(&engine).len(), 2);
    assert!(engine.state.players[0].mana_pool.is_empty());
}

/// The planner of plain lands had the same fault on a hybrid symbol: the
/// Swamp was tried first and stayed in the payment.
#[test]
fn a_hybrid_symbol_taps_only_the_land_that_pays_it() {
    let swamp = || {
        card(
            "a-swamp",
            "Swamp",
            "Basic Land \u{2014} Swamp",
            "",
            "({T}: Add {B}.)",
        )
    };
    let mut engine = main_phase(vec![swamp(), forest("b-forest")], vec![elf("{G/W}")]);
    let action = cast(&engine);
    assert_eq!(action.payment_sources, vec!["b-forest".to_string()]);
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert_eq!(tapped(&engine), vec!["b-forest"]);
}

/// Mana already floating is spent first, and only what pays is spent.
#[test]
fn floating_mana_pays_before_any_land_and_no_more_than_needed() {
    let mut engine = main_phase(
        vec![cavern("cavern", "Elf"), forest("forest")],
        vec![elf("{G/W}")],
    );
    for symbol in ["B", "G"] {
        engine.state.players[0].mana_pool.push(FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        });
    }
    let action = cast(&engine);
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert!(tapped(&engine).is_empty());
    assert_eq!(
        engine.state.players[0]
            .mana_pool
            .iter()
            .map(|mana| mana.symbol.as_str())
            .collect::<Vec<_>>(),
        ["B"]
    );
}
