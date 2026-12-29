//! Damage dealt to a player by a source without infect makes that player
//! lose that much life (CR 120.3a-b): every `lost life this turn` reads it,
//! once.
use super::*;

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let power = type_line.contains("Creature").then(|| "2".to_string());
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
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(compilation.engine_status, "executable", "{name}");
    compilation.card
}

fn bolt() -> CardDefinition {
    compiled(
        "Lightning Bolt",
        "Instant",
        "{R}",
        "Lightning Bolt deals 3 damage to any target.",
    )
}

fn skewer() -> CardDefinition {
    compiled(
        "Skewer the Critics",
        "Sorcery",
        "{2}{R}",
        "Spectacle {R} (You may cast this spell for its spectacle cost rather than its mana cost if an opponent lost life this turn.)\nSkewer the Critics deals 3 damage to any target.",
    )
}

fn ascension() -> CardDefinition {
    compiled(
        "Bloodchief Ascension",
        "Enchantment",
        "{B}",
        "At the beginning of each end step, if an opponent lost 2 or more life this turn, you may put a quest counter on this enchantment. (Damage causes loss of life.)\nWhenever a card is put into an opponent's graveyard from anywhere, if this enchantment has three or more quest counters on it, you may have that player lose 2 life. If you do, you gain 2 life.",
    )
}

/// The first player's battlefield (`p-0`, ...), hand (`h-0`, ...) and red
/// mana, in their main phase.
fn board(battlefield: Vec<CardDefinition>, hand: Vec<CardDefinition>, red: usize) -> GameEngine {
    let mut engine = test_engine(2);
    let instances = |prefix: &str, cards: Vec<CardDefinition>| {
        cards
            .into_iter()
            .enumerate()
            .map(|(index, card)| test_instance(&format!("{prefix}-{index}"), card, "player-0"))
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = instances("p", battlefield);
    engine.state.players[0].hand = instances("h", hand);
    engine.state.players[1].hand.clear();
    engine.state.players[0].mana_pool = (0..red)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn cast(engine: &GameEngine, id: &str, target: &str) -> Option<LegalAction> {
    engine.legal_priority_actions(0).into_iter().find(|action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some(id)
            && action.targets.values().any(
                |chosen| matches!(chosen, TargetRef::Player { player_id } if player_id == target),
            )
    })
}

/// The life `player` lost this turn, by the count of loss events (`amount`)
/// and by the life total history; both always agree.
fn life_lost(engine: &GameEngine, player: &str) -> i32 {
    let of = json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    let counted = json!({
        "kind": "countEventsThisTurn", "event": "lifeLost", "measure": "amount", "player": of,
    });
    let summed = json!({ "kind": "lifeLostThisTurn", "player": of });
    let counted = engine.numeric_expression(&counted, player);
    assert_eq!(counted, engine.numeric_expression(&summed, player));
    counted.expect("the history is read")
}

fn loss_events(engine: &GameEngine, event: Value) -> i32 {
    let expression = json!({ "kind": "countEventsThisTurn", "event": event });
    engine.numeric_expression(&expression, "player-0").unwrap()
}

/// `p-0` deals combat damage to the second player.
fn attack(engine: &mut GameEngine) {
    let attacks = BTreeMap::from([(
        "p-0".to_string(),
        AttackAssignment {
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        },
    )]);
    engine
        .resolve_combat_damage(&attacks, &BTreeMap::new(), &BTreeMap::new())
        .expect("combat damage is dealt");
}

/// The recorded position: burn dealt damage, one red mana is left.
#[test]
fn spectacle_is_offered_after_burn_damage_to_an_opponent() {
    let mut engine = board(vec![], vec![bolt(), skewer()], 2);
    assert!(cast(&engine, "h-1", "player-1").is_none(), "no loss yet");
    let burn = cast(&engine, "h-0", "player-1").expect("Lightning Bolt");
    engine
        .apply_priority_action(&burn, &mut RandomAi::seeded(1))
        .unwrap();
    assert!(cast(&engine, "h-1", "player-1").is_none(), "on the stack");
    engine.resolve_top_stack(&mut RandomAi::seeded(1)).unwrap();
    assert_eq!(engine.state.players[1].life, 17);
    let spectacle = cast(&engine, "h-1", "player-1").expect("spectacle");
    assert_eq!(spectacle.decisions["alternativeCostMode"], "spectacle");
    engine
        .apply_priority_action(&spectacle, &mut RandomAi::seeded(1))
        .unwrap();
    engine.resolve_top_stack(&mut RandomAi::seeded(1)).unwrap();
    assert_eq!(engine.state.players[1].life, 14);
    assert_eq!(life_lost(&engine, "player-1"), 6);
    assert_eq!(life_lost(&engine, "player-0"), 0);
}

/// The caster's own loss is not an opponent's.
#[test]
fn damage_to_oneself_does_not_turn_on_spectacle() {
    let mut engine = board(vec![], vec![bolt(), skewer()], 2);
    let burn = cast(&engine, "h-0", "player-0").expect("Lightning Bolt");
    engine
        .apply_priority_action(&burn, &mut RandomAi::seeded(1))
        .unwrap();
    engine.resolve_top_stack(&mut RandomAi::seeded(1)).unwrap();
    assert_eq!(life_lost(&engine, "player-0"), 3);
    assert!(cast(&engine, "h-1", "player-1").is_none());
}

/// Combat damage counts, with or without lifelink; infect gives poison
/// counters and takes no life (CR 120.3b).
#[test]
fn combat_damage_is_life_lost_except_from_a_source_with_infect() {
    for (name, oracle, lost, gained) in [
        ("Grizzly Bears", "", 2, 0),
        ("Child of Night", "Lifelink", 2, 2),
        ("Glistener Elf", "Infect", 0, 0),
    ] {
        let attacker = compiled(name, "Creature — Test", "{1}{G}", oracle);
        let mut engine = board(vec![attacker, ascension()], vec![skewer()], 1);
        attack(&mut engine);
        assert_eq!(engine.state.players[1].life, 20 - lost, "{name}");
        assert_eq!(engine.state.players[0].life, 20 + gained, "{name}");
        assert_eq!(life_lost(&engine, "player-1"), lost, "{name}");
        assert_eq!(life_lost(&engine, "player-0"), 0, "{name}");
        assert_eq!(
            cast(&engine, "h-0", "player-1").is_some(),
            lost > 0,
            "{name}"
        );
        let trigger = &engine.state.players[0].battlefield[1].definition.rules[0];
        let counted = engine.numeric_expression(&trigger["condition"]["left"], "player-0");
        assert_eq!(counted, Some(lost), "{name}: {trigger}");
    }
}

/// One damage event is one loss, even beside a real loss or in a pattern
/// that names both kinds; the turn's end closes the history.
#[test]
fn damage_and_life_loss_each_count_once() {
    let mut engine = board(
        vec![compiled("Bears", "Creature — Bear", "{G}", "")],
        vec![],
        0,
    );
    engine.state.players[1].life -= 1;
    engine.record_event(
        "lifeLost",
        Some("player-1".to_string()),
        None,
        json!({ "amount": 1 }),
    );
    attack(&mut engine);
    assert_eq!(life_lost(&engine, "player-1"), 3);
    assert_eq!(loss_events(&engine, json!("lifeLost")), 2);
    assert_eq!(loss_events(&engine, json!("damageDealt")), 1);
    assert_eq!(loss_events(&engine, json!(["lifeLost", "damageDealt"])), 2);
    assert_eq!(loss_events(&engine, json!(["lifeGained", "lifeLost"])), 2);
    engine.state.turn_number += 1;
    assert_eq!(life_lost(&engine, "player-1"), 0);
}
