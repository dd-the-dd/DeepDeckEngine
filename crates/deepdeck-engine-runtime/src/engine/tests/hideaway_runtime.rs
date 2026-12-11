//! Hideaway N (CR 702.75a) compiled from real Oracle keyword lines: the
//! entry trigger looks at the top N cards, exiles the chosen one face down
//! (only the looker may see it, CR 406.3), puts the rest on the bottom in a
//! random order, and the linked reader (`the exiled card`, CR 607.2a) plays
//! that card without paying its mana cost when the card's own condition
//! holds as the reader resolves.
use super::*;

const SPINEROCK_KNOLL: &str = "Hideaway 4 (When this land enters, look at the top four cards of your library, exile one face down, then put the rest on the bottom in a random order.)\nThis land enters tapped.\n{T}: Add {R}.\n{R}, {T}: You may play the exiled card without paying its mana cost if an opponent was dealt 7 or more damage this turn.";
const MOSSWORT_BRIDGE: &str = "Hideaway 4 (When this land enters, look at the top four cards of your library, exile one face down, then put the rest on the bottom in a random order.)\nThis land enters tapped.\n{T}: Add {G}.\n{G}, {T}: You may play the exiled card without paying its mana cost if creatures you control have total power 10 or greater.";
const FIGHT_RIGGING: &str = "Hideaway 5 (When this enchantment enters, look at the top five cards of your library, exile one face down, then put the rest on the bottom in a random order.)\nAt the beginning of combat on your turn, put a +1/+1 counter on target creature you control. Then if you control a creature with power 7 or greater, you may play the exiled card without paying its mana cost.";

/// The executable definition of a real card, compiled from its Oracle text.
fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

/// Exiles the card named `exile` when a card is chosen; plays (casts or
/// plays as a land) an offered card only when `play` is set, else declines.
struct Hideaway {
    exile: &'static str,
    play: bool,
}

impl DecisionProvider for Hideaway {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let options = &request.options;
        let plays = |action: &LegalAction| {
            matches!(action.kind, ActionKind::CastSpell | ActionKind::PlayLand)
        };
        if options.iter().any(plays) {
            let wanted = if self.play {
                options.iter().position(plays)
            } else {
                options.iter().position(|action| !plays(action))
            };
            return wanted.ok_or_else(|| EngineError::new("no play or decline option"));
        }
        Ok(options
            .iter()
            .position(|action| {
                serde_json::to_string(action).is_ok_and(|text| text.contains(self.exile))
            })
            .unwrap_or(0))
    }
}

fn card(id: &str, type_line: &str, mana_cost: &str, power: Option<&str>) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    definition.power = power.map(ToOwned::to_owned);
    definition.toughness = power.map(|_| "2".to_string());
    test_instance(id, definition, "player-0")
}

/// Player 0's library, bottom first: two cards below the hideaway window,
/// then `window` (the last one is the top card).
fn engine_with_library(seed: u64, window: &[CardInstance]) -> GameEngine {
    let filler = test_definition("filler", "Basic Land - Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            players: (0..2)
                .map(|index| PlayerDeck {
                    cards: vec![filler.clone(); 4],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        seed,
    )
    .expect("hideaway test setup is valid");
    engine.state.step = GameStep::PrecombatMain;
    let mut library = vec![
        card("deep-a", "Sorcery", "{1}", None),
        card("deep-b", "Sorcery", "{1}", None),
    ];
    library.extend(window.iter().cloned());
    engine.state.players[0].library = library;
    engine
}

/// The top four of the library: three ordinary cards and, on top, `hidden`.
fn window_with(hidden: CardInstance) -> Vec<CardInstance> {
    vec![
        card("look-1", "Instant", "{U}", None),
        card("look-2", "Instant", "{U}", None),
        card("look-3", "Instant", "{U}", None),
        hidden,
    ]
}

fn hidden_creature() -> CardInstance {
    card("hidden-wurm", "Creature - Wurm", "{5}{G}{G}", Some("6"))
}

/// Puts `source` onto player 0's battlefield and resolves its hideaway
/// trigger, exiling `exile`.
fn enter_and_hide(engine: &mut GameEngine, source: CardInstance, exile: &'static str) {
    engine.state.players[0].battlefield.push(source.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let (player, index) = engine
        .permanent_position(&source.instance_id)
        .expect("entered");
    let live = engine.state.players[player].battlefield[index].clone();
    engine.enqueue_enter_battlefield_triggers(&live);
    assert_eq!(engine.state.stack.len(), 1, "one hideaway trigger");
    engine
        .resolve_top_stack(&mut Hideaway { exile, play: false })
        .expect("the hideaway trigger resolves");
}

fn exiled<'a>(engine: &'a GameEngine, id: &str) -> Option<&'a CardInstance> {
    engine.state.players[0]
        .exile
        .iter()
        .find(|card| card.instance_id == id)
}

fn on_battlefield(engine: &GameEngine, id: &str) -> bool {
    engine.permanent_position(id).is_some()
}

/// Activates `source`'s non-mana ability and resolves it (and a spell it
/// casts), playing the exiled card when `play` is set.
fn activate_and_resolve(engine: &mut GameEngine, source: &str, play: bool) {
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some(source)
                && action.decisions.get("manaAbility") != Some(&Value::Bool(true))
        })
        .expect("the hideaway reader is offered");
    let mut provider = Hideaway { exile: "", play };
    engine
        .apply_priority_action(&action, &mut provider)
        .expect("the activation pays its costs");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut provider)
            .expect("the stack resolves");
    }
}

fn spinerock_knoll() -> CardInstance {
    test_instance(
        "spinerock-knoll",
        compiled("Spinerock Knoll", "Land", "", SPINEROCK_KNOLL),
        "player-0",
    )
}

#[test]
fn hideaway_exiles_the_chosen_card_face_down_and_bottoms_the_rest() {
    let mut engine = engine_with_library(11, &window_with(hidden_creature()));
    enter_and_hide(&mut engine, spinerock_knoll(), "hidden-wurm");
    let hidden = exiled(&engine, "hidden-wurm").expect("the chosen card is exiled");
    assert_eq!(hidden.flags.get("faceDown"), Some(&true));
    // CR 406.3: the player who looked may look at it; nobody else may.
    assert!(engine.exiled_card_visible_to("player-0", hidden));
    assert!(!engine.exiled_card_visible_to("player-1", hidden));
    // CR 607.2a: the card is linked to the permanent that exiled it, the
    // record a view uses to show the card under its source.
    assert!(engine.state.rule_modifiers.iter().any(|modifier| {
        modifier["kind"].as_str() == Some("exiledWithSource")
            && modifier["sourceCardInstanceId"].as_str() == Some("spinerock-knoll")
            && modifier["cardInstanceId"].as_str() == Some("hidden-wurm")
    }));
    // A face-up exiled card stays public.
    let mut face_up = hidden.clone();
    face_up.flags.remove("faceDown");
    assert!(engine.exiled_card_visible_to("player-1", &face_up));
    let library = engine.state.players[0]
        .library
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    // The rest is on the bottom (index 0 is the bottom), below the cards
    // that were never looked at.
    let mut bottom = library[..3].to_vec();
    bottom.sort_unstable();
    assert_eq!(bottom, ["look-1", "look-2", "look-3"]);
    assert_eq!(library[3..], ["deep-a", "deep-b"]);
}

#[test]
fn hideaway_bottoms_the_rest_in_a_random_order() {
    let mut orders = std::collections::BTreeSet::new();
    for seed in 1..=24 {
        let mut engine = engine_with_library(seed, &window_with(hidden_creature()));
        enter_and_hide(&mut engine, spinerock_knoll(), "hidden-wurm");
        orders.insert(
            engine.state.players[0].library[..3]
                .iter()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>(),
        );
    }
    assert!(orders.len() > 1, "always the same bottom order: {orders:?}");
}

fn spinerock_with_damage(amounts: &[(&str, i64)]) -> GameEngine {
    let mut engine = engine_with_library(11, &window_with(hidden_creature()));
    enter_and_hide(&mut engine, spinerock_knoll(), "hidden-wurm");
    engine.state.players[0].battlefield.push(mana_source(
        "mountain",
        "Basic Land - Mountain",
        "{R}",
        None,
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for (player, amount) in amounts {
        engine.record_event(
            "damageDealt",
            Some(player.to_string()),
            None,
            json!({ "amount": amount, "combat": true }),
        );
    }
    engine
}

#[test]
fn spinerock_knoll_casts_the_exiled_card_free_once_an_opponent_took_seven() {
    // 4 + 3 to the same opponent this turn: seven or more damage.
    let mut engine = spinerock_with_damage(&[("player-1", 4), ("player-1", 3)]);
    activate_and_resolve(&mut engine, "spinerock-knoll", true);
    assert!(on_battlefield(&engine, "hidden-wurm"));
    assert!(exiled(&engine, "hidden-wurm").is_none());
}

#[test]
fn spinerock_knoll_offers_nothing_below_seven_damage_to_one_opponent() {
    // Six to the opponent and damage to its own controller do not count.
    let mut engine = spinerock_with_damage(&[("player-1", 6), ("player-0", 5)]);
    activate_and_resolve(&mut engine, "spinerock-knoll", true);
    assert!(!on_battlefield(&engine, "hidden-wurm"));
    assert!(exiled(&engine, "hidden-wurm").is_some());
}

fn mosswort_with_powers(powers: &[&str]) -> GameEngine {
    let bridge = test_instance(
        "mosswort-bridge",
        compiled("Mosswort Bridge", "Land", "", MOSSWORT_BRIDGE),
        "player-0",
    );
    let mut engine = engine_with_library(5, &window_with(hidden_creature()));
    enter_and_hide(&mut engine, bridge, "hidden-wurm");
    engine.state.players[0].battlefield.push(mana_source(
        "forest",
        "Basic Land - Forest",
        "{G}",
        None,
    ));
    for (index, power) in powers.iter().enumerate() {
        engine.state.players[0].battlefield.push(card(
            &format!("bear-{index}"),
            "Creature - Bear",
            "{1}{G}",
            Some(power),
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

#[test]
fn mosswort_bridge_reads_the_total_power_of_creatures_you_control() {
    let mut engine = mosswort_with_powers(&["4", "6"]);
    activate_and_resolve(&mut engine, "mosswort-bridge", true);
    assert!(on_battlefield(&engine, "hidden-wurm"), "total power 10");

    let mut engine = mosswort_with_powers(&["4", "5"]);
    activate_and_resolve(&mut engine, "mosswort-bridge", true);
    assert!(!on_battlefield(&engine, "hidden-wurm"), "total power 9");
    assert!(exiled(&engine, "hidden-wurm").is_some());
}

#[test]
fn a_hidden_land_is_played_only_with_a_land_play_left() {
    let hidden_land = card("hidden-land", "Land", "", None);
    for (lands_played, played) in [(0, true), (1, false)] {
        let bridge = test_instance(
            "mosswort-bridge",
            compiled("Mosswort Bridge", "Land", "", MOSSWORT_BRIDGE),
            "player-0",
        );
        let mut engine = engine_with_library(5, &window_with(hidden_land.clone()));
        enter_and_hide(&mut engine, bridge, "hidden-land");
        engine.state.players[0].battlefield.push(mana_source(
            "forest",
            "Basic Land - Forest",
            "{G}",
            None,
        ));
        engine.state.players[0].battlefield.push(card(
            "big-bear",
            "Creature - Bear",
            "{1}{G}",
            Some("10"),
        ));
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        // CR 305.2a-b: a land played as an effect resolves still uses the
        // turn's land play.
        for _ in 0..lands_played {
            engine.record_event("landPlayed", Some("player-0".to_string()), None, json!({}));
        }
        activate_and_resolve(&mut engine, "mosswort-bridge", true);
        assert_eq!(
            on_battlefield(&engine, "hidden-land"),
            played,
            "{lands_played} land(s) played"
        );
    }
}

fn fight_rigging_with_power(power: &str) -> GameEngine {
    let rigging = test_instance(
        "fight-rigging",
        compiled("Fight Rigging", "Enchantment", "{2}{G}", FIGHT_RIGGING),
        "player-0",
    );
    let mut window = window_with(hidden_creature());
    window.insert(0, card("look-0", "Instant", "{U}", None));
    let mut engine = engine_with_library(7, &window);
    enter_and_hide(&mut engine, rigging, "hidden-wurm");
    engine.state.players[0].battlefield.push(card(
        "brawler",
        "Creature - Ape",
        "{3}{G}",
        Some(power),
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.active_player = 0;
    engine.state.step = GameStep::BeginningOfCombat;
    engine.enqueue_step_triggers("beginCombat");
    assert_eq!(
        engine.state.stack.len(),
        1,
        "one beginning-of-combat trigger"
    );
    let mut provider = Hideaway {
        exile: "brawler",
        play: true,
    };
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut provider)
            .expect("the stack resolves");
    }
    engine
}

#[test]
fn fight_rigging_plays_the_exiled_card_once_the_counter_reaches_power_seven() {
    // 6 + the +1/+1 counter put first: power 7 when the condition is read.
    let engine = fight_rigging_with_power("6");
    assert_eq!(
        engine.state.players[0].battlefield[engine.permanent_position("brawler").unwrap().1]
            .counters
            .get("+1/+1"),
        Some(&1)
    );
    assert!(on_battlefield(&engine, "hidden-wurm"));

    let engine = fight_rigging_with_power("5");
    assert!(!on_battlefield(&engine, "hidden-wurm"), "power 6");
    assert!(exiled(&engine, "hidden-wurm").is_some());
}
