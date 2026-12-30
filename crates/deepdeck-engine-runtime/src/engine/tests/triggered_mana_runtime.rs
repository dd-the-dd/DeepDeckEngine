//! A triggered mana ability (CR 605.1b) adds its mana at once (CR 605.4a):
//! it pays the very cost its creature or land was tapped for.
use super::*;

const BADGERMOLE: &str = "Whenever you tap a creature for mana, add an additional {G}.";
const ARBOR: &str = "{T}: Add {G}.";

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let power = type_line.contains("Creature").then(|| "1".to_string());
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: power.clone(),
        toughness: power,
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(compilation.engine_status, "executable", "{name}");
    compilation.card
}

fn badgermole() -> CardDefinition {
    compiled(
        "Badgermole Cub",
        "Creature — Badger Mole",
        "{1}{G}",
        BADGERMOLE,
    )
}

fn arbor() -> CardDefinition {
    compiled("Dryad Arbor", "Land Creature — Forest Dryad", "", ARBOR)
}

fn elf() -> CardDefinition {
    compiled(
        "Llanowar Elves",
        "Creature — Elf Druid",
        "{G}",
        "{T}: Add {G}.",
    )
}

fn forest() -> CardDefinition {
    compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)")
}

fn beast(cost: &str) -> CardDefinition {
    compiled("Beast", "Creature — Beast", cost, "Trample")
}

/// `p-0`, ... on the first player's battlefield, `h-0`, ... in their hand.
fn board(battlefield: Vec<CardDefinition>, hand: Vec<CardDefinition>) -> GameEngine {
    let mut engine = test_engine(2);
    let instances = |prefix: &str, cards: Vec<CardDefinition>| {
        cards
            .into_iter()
            .enumerate()
            .map(|(index, card)| {
                let mut card = test_instance(&format!("{prefix}-{index}"), card, "player-0");
                card.summoning_sick = false;
                card
            })
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = instances("p", battlefield);
    engine.state.players[0].hand = instances("h", hand);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("the board is admitted");
    engine
}

fn actions(engine: &GameEngine, id: &str) -> Vec<LegalAction> {
    engine
        .try_legal_priority_actions(0)
        .unwrap_or_else(|error| panic!("{}", error.message()))
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some(id))
        .collect()
}

fn play(engine: &mut GameEngine, id: &str) {
    let action = actions(engine, id)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{id} has an action"));
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .unwrap_or_else(|error| panic!("{}", error.message()));
}

fn pool(engine: &GameEngine) -> String {
    engine.state.players[0]
        .mana_pool
        .iter()
        .map(|mana| mana.symbol.as_str())
        .collect()
}

/// A recorded turn: eight mana with the Cub's, and the spell never offered.
#[test]
fn the_added_mana_pays_the_spell_its_creature_is_tapped_for() {
    let battlefield = || vec![badgermole(), arbor(), elf(), forest()];
    let engine = board(battlefield(), vec![beast("{3}{G}{G}"), beast("{4}{G}{G}")]);
    assert!(!actions(&engine, "h-0").is_empty(), "2 + 2 + 1 pays five");
    assert!(actions(&engine, "h-1").is_empty(), "and no more than five");

    let mut engine = board(battlefield(), vec![beast("{3}{G}{G}")]);
    play(&mut engine, "h-0");
    assert_eq!(engine.state.stack.len(), 1, "the spell alone");
    assert_eq!(pool(&engine), "", "each unit is spent once");
}

#[test]
fn a_creature_tapped_by_hand_adds_it_at_once_and_a_land_does_not() {
    let mut engine = board(vec![badgermole(), arbor(), forest()], Vec::new());
    play(&mut engine, "p-1");
    assert!(engine.state.stack.is_empty());
    assert_eq!(pool(&engine), "GG");
    play(&mut engine, "p-2");
    assert_eq!(pool(&engine), "GGG");
}

#[test]
fn two_observers_each_add_theirs_and_what_is_left_stays_in_the_pool() {
    let cubs = || vec![badgermole(), badgermole(), elf()];
    let engine = board(cubs(), vec![beast("{2}{G}"), beast("{3}{G}")]);
    assert!(!actions(&engine, "h-0").is_empty());
    assert!(actions(&engine, "h-1").is_empty());

    let mut engine = board(cubs(), vec![beast("{G}")]);
    play(&mut engine, "h-0");
    assert_eq!(pool(&engine), "GG");
}

#[test]
fn a_trigger_that_adds_no_mana_waits_on_the_stack() {
    let manabarbs = compiled(
        "Manabarbs",
        "Enchantment",
        "{3}{R}",
        "Whenever a player taps a land for mana, this enchantment deals 1 damage to that player.",
    );
    let mut engine = board(vec![badgermole(), manabarbs, arbor()], Vec::new());
    play(&mut engine, "p-2");
    assert_eq!(pool(&engine), "GG");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].card.instance_id, "p-1");
}

#[test]
fn mana_of_any_type_the_land_produced_is_one_of_its_types() {
    let flare = compiled(
        "Mana Flare",
        "Enchantment",
        "{2}{R}",
        "Whenever a player taps a land for mana, that player adds one mana of any type that land produced.",
    );
    let mut engine = board(
        vec![flare, forest()],
        vec![beast("{1}{G}"), beast("{1}{R}")],
    );
    assert!(!actions(&engine, "h-0").is_empty());
    assert!(actions(&engine, "h-1").is_empty());
    play(&mut engine, "p-1");
    assert_eq!(pool(&engine), "GG");
}

/// Sacrificed, not tapped (CR 106.12a): nothing triggers.
#[test]
fn a_mana_ability_without_a_tap_cost_does_not_tap_for_mana() {
    let scion = compiled(
        "Eldrazi Scion",
        "Creature — Eldrazi Scion",
        "",
        "Sacrifice this creature: Add {C}.",
    );
    let mut engine = board(vec![badgermole(), scion], Vec::new());
    play(&mut engine, "p-1");
    assert_eq!(pool(&engine), "C");
    assert!(engine.state.stack.is_empty());
}

/// Its `if` is read as the land is tapped (CR 603.4).
#[test]
fn a_condition_not_met_adds_nothing() {
    let rikala = compiled(
        "Rikala",
        "Creature — Homarid",
        "{2}{U}",
        "Whenever you tap a Forest for mana, if there are three or more tide counters on Rikala, add an additional {U}.",
    );
    for (tides, expected) in [(2, "G"), (3, "GU")] {
        let mut engine = board(vec![rikala.clone(), forest()], vec![beast("{1}{U}")]);
        engine.state.players[0].battlefield[0]
            .counters
            .insert("tide".to_string(), tides);
        assert_eq!(!actions(&engine, "h-0").is_empty(), tides == 3);
        play(&mut engine, "p-1");
        assert_eq!(pool(&engine), expected);
        assert!(engine.state.stack.is_empty());
    }
}

/// An ability that sees a permanent tapped for mana, and adds none, needs the
/// {T} cost as well (CR 106.12a).
#[test]
fn an_artifact_sacrificed_for_mana_was_not_tapped_for_it() {
    let barbs = compiled(
        "Barbs",
        "Enchantment",
        "{3}{R}",
        "Whenever a player taps an artifact for mana, this enchantment deals 1 damage to that player.",
    );
    for (cost, triggers) in [("{T}", 1), ("Sacrifice this artifact", 0)] {
        let rock = compiled("Rock", "Artifact", "{1}", &format!("{cost}: Add {{C}}."));
        let mut engine = board(vec![barbs.clone(), rock], Vec::new());
        play(&mut engine, "p-1");
        assert_eq!(pool(&engine), "C");
        assert_eq!(engine.state.stack.len(), triggers, "{cost}");
    }
}

/// The land makes one mana, its Aura another: neither is two.
#[test]
fn what_an_aura_adds_is_not_mana_the_land_made() {
    let sphere = compiled(
        "Damping Sphere",
        "Artifact",
        "{2}",
        "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.\nEach spell a player casts costs {1} more to cast for each other spell that player has cast this turn.",
    );
    let growth = compiled(
        "Wild Growth",
        "Enchantment — Aura",
        "{G}",
        "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.",
    );
    let tomb = compiled("Tomb", "Land", "", "{T}: Add {C}{C}.");
    for (land, expected) in [(forest(), "GG"), (tomb, "CG")] {
        let mut engine = board(vec![sphere.clone(), land, growth.clone()], Vec::new());
        engine.state.players[0].battlefield[2].attached_to = Some("p-1".to_string());
        play(&mut engine, "p-1");
        assert_eq!(pool(&engine), expected);
    }
}

/// The ability adds mana, so all of it is done at once, its damage too
/// (CR 605.1b, 605.4a): after the mana, and once for each land tapped.
#[test]
fn what_a_triggered_mana_ability_does_besides_is_done_at_once() {
    let overabundance = || {
        compiled(
            "Overabundance",
            "Enchantment",
            "{1}{R}{G}",
            "Whenever a player taps a land for mana, that player adds one mana of any type that land produced, and this enchantment deals 1 damage to the player.",
        )
    };
    let mut engine = board(vec![overabundance(), forest()], Vec::new());
    play(&mut engine, "p-1");
    assert_eq!(pool(&engine), "GG");
    assert_eq!(engine.state.players[0].life, 19);
    assert!(engine.state.stack.is_empty());

    let mut engine = board(
        vec![overabundance(), forest(), forest()],
        vec![beast("{3}{G}")],
    );
    play(&mut engine, "h-0");
    assert_eq!(pool(&engine), "");
    assert_eq!(engine.state.players[0].life, 18);
    assert_eq!(engine.state.players[1].life, 20);
    assert_eq!(engine.state.stack.len(), 1, "the spell alone");
}

#[test]
fn neither_the_mana_nor_the_damage_without_its_condition() {
    let gremlin = compiled(
        "Barbflare Gremlin",
        "Creature — Gremlin",
        "{2}{R}",
        "Whenever a player taps a land for mana, if this creature is tapped, that player adds one mana of any type that land produced. Then that land deals 1 damage to that player.",
    );
    for (tapped, expected, life) in [(true, "GG", 19), (false, "G", 20)] {
        let mut engine = board(vec![gremlin.clone(), forest()], Vec::new());
        engine.state.players[0].battlefield[0].tapped = tapped;
        play(&mut engine, "p-1");
        assert_eq!(pool(&engine), expected);
        assert_eq!(engine.state.players[0].life, life);
        assert!(engine.state.stack.is_empty());
    }
}

#[test]
fn the_land_tapped_for_more_mana_stays_tapped_at_once() {
    let night = compiled(
        "Winter's Night",
        "World Enchantment",
        "{R}{G}{W}",
        "Whenever a player taps a snow land for mana, that player adds one mana of any type that land produced. That land doesn't untap during its controller's next untap step.",
    );
    let snow = compiled(
        "Snow-Covered Forest",
        "Basic Snow Land — Forest",
        "",
        "({T}: Add {G}.)",
    );
    let mut engine = board(vec![night, snow, forest()], Vec::new());
    for (land, expected) in [("p-1", "GG"), ("p-2", "GGG")] {
        play(&mut engine, land);
        assert_eq!(pool(&engine), expected);
        assert!(engine.state.stack.is_empty());
        let held = engine.state.rule_modifiers.iter();
        let held = held.filter(|modifier| value_kind(modifier) == Some("skipNextUntap"));
        assert_eq!(held.count(), 1, "the snow land alone, once");
    }
}
