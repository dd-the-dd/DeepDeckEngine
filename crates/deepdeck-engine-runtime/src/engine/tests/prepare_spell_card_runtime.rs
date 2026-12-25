//! A card with a prepare spell, given as the whole card's data: both halves
//! of its name, mana cost and type line. Outside the prepared copy the card
//! is only its creature, so it is offered for the creature's mana cost, it
//! enters prepared, and its spell is then cast for the spell's own cost.
use super::*;

const NAME: &str = "Carnivorous Cultivator";
const CREATURE: &str = "Creature \u{2014} Elf Warlock";

fn cultivator() -> CardDefinition {
    let face = |id: &str, name: &str, type_line: &str, mana: &str, text: &str| OracleCardFace {
        id: id.to_string(),
        loyalty: None,
        mana_cost: Some(mana.to_string()),
        name: name.to_string(),
        oracle_text: text.to_string(),
        power: None,
        toughness: None,
        type_line: type_line.to_string(),
    };
    let compilation = compile_playable_card(PlayableCardInput {
        face_id: Some("cultivator".to_string()),
        id: "cultivator".to_string(),
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        oracle: OracleCardParseRequest {
            card_name: format!("{NAME} // Enroot"),
            type_line: format!("{CREATURE} // Sorcery"),
            mana_cost: Some("{1}{G} // {G}".to_string()),
            oracle_text: None,
            layout: Some("prepare".to_string()),
            faces: vec![
                face(
                    "cultivator",
                    NAME,
                    CREATURE,
                    "{1}{G}",
                    "Deathtouch\nThis creature enters prepared.",
                ),
                face(
                    "enroot",
                    "Enroot",
                    "Sorcery",
                    "{G}",
                    "Search your library for a land card, put it into your graveyard, then shuffle.",
                ),
            ],
        },
        power: Some("2".to_string()),
        toughness: Some("3".to_string()),
    })
    .expect("the card has a playable permanent face");
    let mut card = compilation.card;
    // The whole card's own printed fields, as a card database lists them.
    card.name = format!("{NAME} // Enroot");
    card.type_line = format!("{CREATURE} // Sorcery");
    card.mana_cost = "{1}{G} // {G}".to_string();
    card
}

fn float(engine: &mut GameEngine, symbols: &[&str]) {
    engine.state.players[0].mana_pool = symbols
        .iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
}

fn casts(engine: &GameEngine) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .collect()
}

#[test]
fn a_whole_card_with_a_prepare_spell_is_cast_for_its_creature_cost() {
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 7,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![cultivator(); 12],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        5,
    )
    .expect("the setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].hand.truncate(1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let card = &engine.state.players[0].hand[0].definition;
    assert_eq!(card.name, NAME);
    assert_eq!(card.type_line, CREATURE);
    assert_eq!(card.mana_cost, "{1}{G}");

    float(&mut engine, &["G"]);
    assert!(
        casts(&engine).is_empty(),
        "one mana does not pay {{1}}{{G}}"
    );
    float(&mut engine, &["U", "G"]);
    let offered = casts(&engine);
    assert_eq!(offered.len(), 1, "{offered:?}");
    engine
        .apply_priority_action(&offered[0], &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert!(engine.state.players[0].mana_pool.is_empty());
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the creature resolves");
    let permanent = engine.state.players[0]
        .battlefield
        .first()
        .expect("the creature is on the battlefield");
    assert_eq!(permanent.flags.get("prepared"), Some(&true));

    // The prepared copy: a sorcery for {G}.
    assert!(casts(&engine).is_empty());
    float(&mut engine, &["G"]);
    let offered = casts(&engine);
    assert_eq!(offered.len(), 1, "{offered:?}");
    engine
        .apply_priority_action(&offered[0], &mut EmeritusDecisionProvider)
        .expect("the prepared spell is cast");
    let spell = engine.state.stack.last().expect("the spell copy");
    assert_eq!(spell.card.definition.name, "Enroot");
    assert_eq!(
        engine.state.players[0].battlefield[0].flags.get("prepared"),
        Some(&false),
        "casting the copy unprepares its creature"
    );
}
