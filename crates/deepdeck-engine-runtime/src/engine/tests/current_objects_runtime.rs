//! What a rule reads is what the objects are now: `loses life` sees damage
//! (CR 120.3a), and an activation finds its source again after its payment
//! moved other permanents.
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

const BLOOD: &str = "Whenever an opponent loses life, you gain that much life.";

fn blood() -> CardDefinition {
    compiled("Exquisite Blood", "Enchantment", "{4}{B}", BLOOD)
}

fn petal() -> CardDefinition {
    compiled(
        "Lotus Petal",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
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

/// The attackers deal combat damage to the second player.
fn attack(engine: &mut GameEngine, attackers: &[&str]) {
    let attacks = attackers
        .iter()
        .map(|attacker| {
            let assignment = AttackAssignment {
                defender: TargetRef::Player {
                    player_id: "player-1".to_string(),
                },
                defending_player_id: "player-1".to_string(),
            };
            (attacker.to_string(), assignment)
        })
        .collect::<BTreeMap<_, _>>();
    engine
        .resolve_combat_damage(&attacks, &BTreeMap::new(), &BTreeMap::new())
        .expect("combat damage is dealt");
}

fn resolve_stack(engine: &mut GameEngine) {
    while !engine.state.stack.is_empty() {
        engine.resolve_top_stack(&mut RandomAi::seeded(1)).unwrap();
    }
}

fn life(engine: &GameEngine) -> [i32; 2] {
    [0, 1].map(|player: usize| engine.state.players[player].life)
}

#[test]
fn whenever_a_player_loses_life_sees_combat_damage() {
    for (oracle, expected) in [("", [22, 18]), ("Infect", [20, 20])] {
        let attacker = compiled("Attacker", "Creature — Test", "{1}{G}", oracle);
        let mut engine = board(vec![attacker, blood()], vec![], 0);
        attack(&mut engine, &["p-0"]);
        assert_eq!(engine.state.stack.len(), usize::from(expected[1] < 20));
        resolve_stack(&mut engine);
        assert_eq!(life(&engine), expected, "{oracle}");
    }
}

/// Simultaneous combat damage (CR 510.2) is one loss of its total, also when
/// lifelink records come between the two creatures' damage.
#[test]
fn combat_damage_of_several_creatures_is_one_loss_of_life() {
    let attacker = compiled("Attacker", "Creature — Test", "{1}{G}", "Lifelink");
    let watcher = compiled(
        "Watcher",
        "Enchantment",
        "{B}",
        "Whenever you lose life for the first time each turn, you gain 1 life.",
    );
    let mut engine = board(vec![attacker.clone(), attacker, blood()], vec![], 0);
    engine.state.players[1].battlefield = vec![test_instance("watcher", watcher, "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    attack(&mut engine, &["p-0", "p-1"]);
    let amounts = engine
        .state
        .stack
        .iter()
        .map(|object| object.decisions["lifeLostAmount"].clone())
        .collect::<Vec<_>>();
    assert_eq!(amounts, [json!(4), json!(4)]);
    resolve_stack(&mut engine);
    assert_eq!(life(&engine), [28, 17]);
}

#[test]
fn whenever_a_player_loses_life_sees_a_spells_damage() {
    let mut engine = board(vec![blood()], vec![bolt(), bolt()], 2);
    for (id, target, expected) in [("h-0", "player-1", [23, 17]), ("h-1", "player-0", [20, 17])] {
        let burn = cast(&engine, id, target).expect("Lightning Bolt");
        engine
            .apply_priority_action(&burn, &mut RandomAi::seeded(1))
            .unwrap();
        resolve_stack(&mut engine);
        assert_eq!(life(&engine), expected);
    }
}

/// Damage to every player at once: one loss for each of them.
#[test]
fn whenever_a_player_loses_life_sees_damage_to_each_player() {
    let rift = compiled(
        "Flame Rift",
        "Sorcery",
        "{1}{R}",
        "Flame Rift deals 4 damage to each player.",
    );
    let mut engine = board(vec![blood()], vec![rift], 2);
    let spell = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.kind == ActionKind::CastSpell)
        .expect("Flame Rift");
    engine
        .apply_priority_action(&spell, &mut RandomAi::seeded(1))
        .unwrap();
    resolve_stack(&mut engine);
    assert_eq!(life(&engine), [20, 16]);
}

#[test]
fn damage_is_the_first_loss_of_life_of_a_turn() {
    let watcher = compiled(
        "Watcher",
        "Enchantment",
        "{B}",
        "Whenever you lose life for the first time each turn, you gain 1 life.",
    );
    let mut engine = board(vec![watcher], vec![bolt(), bolt()], 2);
    for (id, expected) in [("h-0", 18), ("h-1", 15)] {
        let burn = cast(&engine, id, "player-0").expect("Lightning Bolt");
        engine
            .apply_priority_action(&burn, &mut RandomAi::seeded(1))
            .unwrap();
        resolve_stack(&mut engine);
        assert_eq!(life(&engine)[0], expected, "{id}");
    }
}

/// CR 702.179d: speed increases when an opponent loses life, by damage too.
#[test]
fn damage_to_an_opponent_increases_speed_once_each_turn() {
    let attacker = compiled("Attacker", "Creature — Test", "{1}{G}", "");
    let mut engine = board(vec![attacker], vec![], 0);
    engine.state.players[0]
        .counters
        .insert(state_condition_atoms::SPEED_COUNTER.to_string(), 1);
    for _ in 0..2 {
        attack(&mut engine, &["p-0"]);
        resolve_stack(&mut engine);
        assert_eq!(
            engine.state.players[0].counters[state_condition_atoms::SPEED_COUNTER],
            2
        );
    }
}

fn activation(engine: &GameEngine, id: &str) -> Option<LegalAction> {
    engine.legal_priority_actions(0).into_iter().find(|action| {
        action.kind == ActionKind::ActivateAbility && action.card_instance_id.as_deref() == Some(id)
    })
}

/// A Lotus Petal before two copies of the source, whose first is activated
/// with the Petal's mana.
fn activated_after_a_petal(oracle: &str) -> GameEngine {
    let source = compiled("Source", "Artifact", "{1}", oracle);
    let mut engine = board(vec![petal(), source.clone(), source], vec![], 0);
    for permanent in &mut engine.state.players[0].battlefield[1..] {
        permanent.counters.insert("charge".to_string(), 2);
    }
    let action = activation(&engine, "p-1").expect("the Petal pays for it");
    engine
        .apply_priority_action(&action, &mut RandomAi::seeded(1))
        .unwrap();
    let left = &engine.state.players[0].battlefield;
    assert_eq!(left.len(), 2, "the Petal was sacrificed");
    engine
}

#[test]
fn a_use_is_counted_on_the_source_after_a_sacrifice_paid_for_it() {
    let mut engine = activated_after_a_petal("{R}: You gain 1 life. Activate only once each turn.");
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "R".to_string(),
        spend_restriction: None,
    }];
    assert!(activation(&engine, "p-1").is_none(), "used this turn");
    assert!(activation(&engine, "p-2").is_some(), "not used");
}

#[test]
fn counters_are_removed_from_the_source_after_a_sacrifice_paid_for_it() {
    let engine = activated_after_a_petal(
        "{R}, Remove a charge counter from this artifact: You gain 1 life.",
    );
    let counters = |index: usize| engine.state.players[0].battlefield[index].counters["charge"];
    assert_eq!([counters(0), counters(1)], [1, 2]);
}

/// Life paid is life lost (CR 119.4), and its triggers go on the stack above
/// the spell it paid for (CR 603.3).
#[test]
fn life_paid_for_a_spell_is_lost_and_triggers_above_it() {
    let spell = compiled(
        "Costly Gift",
        "Instant",
        "{R}",
        "As an additional cost to cast this spell, pay 3 life.\nYou gain 1 life.",
    );
    let mut engine = board(vec![], vec![spell], 1);
    engine.state.players[1].battlefield = vec![test_instance("blood", blood(), "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.kind == ActionKind::CastSpell)
        .expect("the spell is castable");
    engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(1))
        .unwrap();
    let controllers = engine
        .state
        .stack
        .iter()
        .map(|object| object.controller.as_str())
        .collect::<Vec<_>>();
    assert_eq!(controllers, ["player-0", "player-1"]);
    engine.resolve_top_stack(&mut RandomAi::seeded(1)).unwrap();
    assert_eq!(life(&engine), [17, 23]);
    resolve_stack(&mut engine);
    assert_eq!(life(&engine), [18, 23]);
}

#[test]
fn life_paid_for_mana_is_lost_this_turn() {
    let confluence = compiled(
        "Confluence",
        "Land",
        "",
        "{T}, Pay 1 life: Add one mana of any color.",
    );
    let mut engine = board(vec![confluence], vec![], 0);
    engine.state.players[1].battlefield = vec![test_instance("blood", blood(), "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    let mana = activation(&engine, "p-0").expect("the land makes mana");
    engine
        .apply_priority_action(&mana, &mut RandomAi::seeded(1))
        .unwrap();
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    let lost = json!({ "kind": "lifeLostThisTurn" });
    assert_eq!(engine.numeric_expression(&lost, "player-0"), Some(1));
    resolve_stack(&mut engine);
    assert_eq!(life(&engine), [19, 21]);
}

/// CR 702.179d: an opponent who pays life loses it.
#[test]
fn an_opponents_life_payment_increases_speed() {
    let source = compiled("Source", "Artifact", "{1}", "Pay 1 life: You gain 2 life.");
    let mut engine = board(vec![], vec![], 0);
    engine.state.players[0]
        .counters
        .insert(state_condition_atoms::SPEED_COUNTER.to_string(), 1);
    engine.state.players[1].battlefield = vec![test_instance("source", source, "player-1")];
    engine.state.priority_player = Some(1);
    engine.admit_explicit_test_fixture_objects().unwrap();
    let pay = engine
        .legal_priority_actions(1)
        .into_iter()
        .find(|action| action.kind == ActionKind::ActivateAbility)
        .expect("the ability is activatable");
    engine
        .apply_priority_action(&pay, &mut RandomAi::seeded(1))
        .unwrap();
    resolve_stack(&mut engine);
    assert_eq!(life(&engine), [20, 21]);
    assert_eq!(
        engine.state.players[0].counters[state_condition_atoms::SPEED_COUNTER],
        2
    );
}

/// Karn's Sylex: no life for spells (Phyrexian mana, CR 107.4f, and costs)
/// or for abilities, except mana abilities.
#[test]
fn a_player_kept_from_paying_life_still_makes_mana_with_it() {
    let sylex = compiled(
        "Karn's Sylex",
        "Legendary Artifact",
        "{3}",
        "Karn's Sylex enters tapped.\nPlayers can't pay life to cast spells or to activate abilities that aren't mana abilities.\n{X}, {T}, Exile Karn's Sylex: Destroy each nonland permanent with mana value X or less. Activate only as a sorcery.",
    );
    let island = compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)");
    let confluence = compiled(
        "Confluence",
        "Land",
        "",
        "{T}, Pay 1 life: Add one mana of any color.",
    );
    let source = compiled("Source", "Artifact", "{1}", "Pay 1 life: You gain 2 life.");
    let probe = || compiled("Probe", "Sorcery", "{U/P}", "Draw a card.");
    let gift = compiled(
        "Costly Gift",
        "Instant",
        "{0}",
        "As an additional cost to cast this spell, pay 3 life.\nYou gain 1 life.",
    );
    let offered = |engine: &GameEngine, id: &str| {
        engine
            .legal_priority_actions(0)
            .iter()
            .any(|action| action.card_instance_id.as_deref() == Some(id))
    };
    let battlefield = |with_sylex: bool, land: &CardDefinition| {
        let mut cards = vec![source.clone(), land.clone()];
        if with_sylex {
            cards.push(sylex.clone());
        }
        board(cards, vec![probe(), gift.clone()], 0)
    };
    let hand =
        |engine: &GameEngine, index: usize| engine.state.players[0].hand[index].instance_id.clone();

    let free = battlefield(false, &island);
    assert!(offered(&free, "p-0"));
    assert!(offered(&free, &hand(&free, 1)));

    let mut held = battlefield(true, &island);
    assert!(!offered(&held, "p-0"));
    assert!(!offered(&held, &hand(&held, 1)));
    // The Phyrexian symbol is paid with blue mana only.
    assert!(offered(&held, &hand(&held, 0)));
    held.state.players[0].battlefield[1].tapped = true;
    assert!(!offered(&held, &hand(&held, 0)));

    // A mana ability may still be paid with life, for that same spell.
    let mana = battlefield(true, &confluence);
    assert!(offered(&mana, "p-1"));
    assert!(offered(&mana, &hand(&mana, 0)));
}
