//! Automatic payment keeps the colors the rest of the hand needs: among the
//! legal payments it spends first the sources whose colors the hand asks for
//! least, and never taps a source the payment does not need.
use super::*;
use crate::engine::mana_hand_preference::{add_mana_cost_demand, color_weights, preference_cost};
use crate::model::{PlayableCardInput, compile_playable_card};

fn land(id: &str, basic_type: &str) -> CardInstance {
    test_instance(
        id,
        test_definition(id, &format!("Basic Land - {basic_type}")),
        "player-0",
    )
}

/// A vanilla creature card: castable at sorcery speed with no rules.
fn spell(id: &str, mana_cost: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature - Test");
    definition.mana_cost = mana_cost.to_string();
    test_instance(id, definition, "player-0")
}

/// `{T}: Add {C}{C}. This land deals 2 damage to you.`: an untapped source
/// whose only followup harms its controller is paid in activation order, so
/// it puts the payment on the ordered search.
fn ancient_tomb(id: &str) -> CardInstance {
    let definition = compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: "Ancient Tomb".into(),
            type_line: "Land".into(),
            mana_cost: None,
            oracle_text: Some("{T}: Add {C}{C}. This land deals 2 damage to you.".into()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("Ancient Tomb compiles")
    .card;
    test_instance(id, definition, "player-0")
}

fn main_phase(battlefield: Vec<CardInstance>, hand: Vec<CardInstance>) -> GameEngine {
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

/// The automatic payment of the one way to cast `spell_id`.
fn cast(engine: &GameEngine, spell_id: &str) -> LegalAction {
    let actions = engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(spell_id)
        })
        .collect::<Vec<_>>();
    assert_eq!(actions.len(), 1, "one way to cast {spell_id}: {actions:#?}");
    actions.into_iter().next().unwrap()
}

fn sorted(sources: &[String]) -> Vec<&str> {
    let mut sources = sources.iter().map(String::as_str).collect::<Vec<_>>();
    sources.sort_unstable();
    sources
}

fn ordered_payment(action: &LegalAction) -> bool {
    action.decisions["manaPayment"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|receipt| receipt["orderedManaPayment"] == json!(true))
}

fn untapped(engine: &GameEngine) -> Vec<&str> {
    let mut ids = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| !permanent.tapped)
        .map(|permanent| permanent.instance_id.as_str())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

/// The hand still needs {R} and {W}: a generic {1} is paid with the Island,
/// although the Mountain and the Plains come first on the battlefield.
#[test]
fn a_generic_cost_spends_the_color_the_hand_does_not_need() {
    let mut engine = main_phase(
        vec![
            land("a-mountain", "Mountain"),
            land("b-plains", "Plains"),
            land("c-island", "Island"),
        ],
        vec![
            spell("generic-spell", "{1}"),
            spell("red-spell", "{R}"),
            spell("white-spell", "{W}"),
        ],
    );
    let action = cast(&engine, "generic-spell");
    assert!(!ordered_payment(&action));
    assert_eq!(action.payment_sources, vec!["c-island".to_string()]);

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    assert_eq!(untapped(&engine), vec!["a-mountain", "b-plains"]);
}

/// Two Mountains, one Plains and an Island for a hand that needs {R} and
/// {W}: {2} spends the Island and one Mountain and keeps one source of each
/// color, instead of the two Mountains that come first.
#[test]
fn a_payment_keeps_one_source_of_each_color_the_hand_needs() {
    let mut engine = main_phase(
        vec![
            land("a-mountain", "Mountain"),
            land("b-mountain", "Mountain"),
            land("c-plains", "Plains"),
            land("d-island", "Island"),
        ],
        vec![
            spell("generic-spell", "{2}"),
            spell("red-spell", "{R}"),
            spell("white-spell", "{W}"),
        ],
    );
    let action = cast(&engine, "generic-spell");
    assert_eq!(
        sorted(&action.payment_sources),
        vec!["a-mountain", "d-island"]
    );

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    assert_eq!(untapped(&engine), vec!["b-mountain", "c-plains"]);
}

/// With no other card in hand the old order stands: the first basic land.
#[test]
fn an_empty_hand_keeps_the_battlefield_order() {
    let engine = main_phase(
        vec![land("a-mountain", "Mountain"), land("b-island", "Island")],
        vec![spell("generic-spell", "{1}")],
    );
    assert_eq!(
        cast(&engine, "generic-spell").payment_sources,
        vec!["a-mountain".to_string()]
    );
}

/// The ordered search (an untapped Ancient Tomb puts the payment there)
/// pays {W} with the Plains alone: it no longer taps the four Forests that
/// come before it on the battlefield.
#[test]
fn an_ordered_payment_taps_only_the_sources_it_needs() {
    let mut engine = main_phase(
        vec![
            land("a-forest-1", "Forest"),
            land("a-forest-2", "Forest"),
            land("a-forest-3", "Forest"),
            land("a-forest-4", "Forest"),
            land("b-plains", "Plains"),
            ancient_tomb("z-tomb"),
        ],
        vec![spell("white-spell", "{W}")],
    );
    let action = cast(&engine, "white-spell");
    assert!(ordered_payment(&action));
    assert_eq!(action.payment_sources, vec!["b-plains".to_string()]);

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    assert_eq!(
        untapped(&engine),
        vec![
            "a-forest-1",
            "a-forest-2",
            "a-forest-3",
            "a-forest-4",
            "z-tomb"
        ]
    );
    assert!(engine.state.players[0].mana_pool.is_empty());
}

/// The ordered search follows the hand too: {1} is paid with the Island.
#[test]
fn an_ordered_generic_cost_spends_the_color_the_hand_does_not_need() {
    let engine = main_phase(
        vec![
            land("a-mountain", "Mountain"),
            land("b-plains", "Plains"),
            land("c-island", "Island"),
            ancient_tomb("z-tomb"),
        ],
        vec![
            spell("generic-spell", "{1}"),
            spell("red-spell", "{R}"),
            spell("white-spell", "{W}"),
        ],
    );
    let action = cast(&engine, "generic-spell");
    assert!(ordered_payment(&action));
    assert_eq!(action.payment_sources, vec!["c-island".to_string()]);
}

#[test]
fn hybrid_and_phyrexian_symbols_ask_for_each_of_their_colors_once() {
    let mut demand = [0; 5];
    add_mana_cost_demand("{2}{W}{W}{W/U}{R/P}{G/G}", &mut demand);
    assert_eq!(demand, [3, 1, 0, 1, 1]);
}

#[test]
fn a_scarce_needed_color_weighs_more_than_a_plentiful_one() {
    let weights = color_weights(&[1, 0, 0, 1, 0], &[1, 1, 0, 2, 0]);
    let plains = preference_cost(&weights, &[true, false, false, false, false]);
    let mountain = preference_cost(&weights, &[false, false, false, true, false]);
    let island = preference_cost(&weights, &[false, true, false, false, false]);
    assert_eq!(island, 0);
    assert!(mountain < plains, "{mountain} < {plains}");
}

/// {1}{W} paid automatically in the ordered search taps exactly two lands:
/// the Plains and one Forest, never every Forest before the Plains, and
/// leaves no mana floating for later spells to miss.
#[test]
fn an_ordered_one_white_cost_taps_exactly_two_lands() {
    let mut engine = main_phase(
        vec![
            land("a-forest-1", "Forest"),
            land("a-forest-2", "Forest"),
            land("a-forest-3", "Forest"),
            land("a-forest-4", "Forest"),
            land("b-plains-1", "Plains"),
            land("b-plains-2", "Plains"),
            ancient_tomb("z-tomb"),
        ],
        vec![spell("barricade", "{1}{W}")],
    );
    let action = cast(&engine, "barricade");
    assert!(ordered_payment(&action));
    assert_eq!(
        action.payment_sources.len(),
        2,
        "{:?}",
        action.payment_sources
    );
    assert_eq!(
        action
            .payment_sources
            .iter()
            .filter(|source| source.contains("plains"))
            .count(),
        1
    );

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    assert_eq!(untapped(&engine).len(), 5);
    assert!(engine.state.players[0].mana_pool.is_empty());
}

/// An Aura that grants its land `{T}: Add one mana of any color.` (the
/// attachment grant): {1}{W} still taps exactly two lands, and the
/// granted ability is spent at most once.
#[test]
fn a_granted_mana_ability_on_an_enchanted_land_pays_exactly_the_cost() {
    let aura = compile_playable_card(PlayableCardInput {
        id: "aura".to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: "Test Sprawl".into(),
            type_line: "Enchantment — Aura".into(),
            mana_cost: Some("{G}".into()),
            oracle_text: Some(
                "Enchant land\nEnchanted land has \"{T}: Add one mana of any color.\"".into(),
            ),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the Aura compiles")
    .card;
    let mut aura = test_instance("z-aura", aura, "player-0");
    aura.attached_to = Some("a-forest".to_string());
    let mut engine = main_phase(
        vec![
            land("a-forest", "Forest"),
            land("b-forest", "Forest"),
            land("c-plains", "Plains"),
            aura,
        ],
        vec![spell("barricade", "{1}{W}")],
    );
    let action = cast(&engine, "barricade");
    assert_eq!(
        action.payment_sources.len(),
        2,
        "{:?}",
        action.payment_sources
    );

    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spell is cast");
    // One land and the Aura stay untapped.
    assert_eq!(untapped(&engine).len(), 2);
    assert!(engine.state.players[0].mana_pool.is_empty());
}
