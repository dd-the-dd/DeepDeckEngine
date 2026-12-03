//! Runtime proofs of the event-language residual matchers: the ownership
//! relation of a zone-change pattern (CR 108.3), the attackers of one
//! attacked player left unblocked and the occurrence's other player (CR
//! 506.2, 509.1h), a superlative attacked player (CR 506.2), mill events
//! per card and per instruction (CR 701.17, 603.2c) and the cast-record
//! facts of a spell-cast pattern (CR 601.2b-f, 702.33d).
use super::*;
use serde_json::json;

use crate::engine::cast_events::{CastEventRecord, CastSubject, cast_decisions_kicked};
use crate::engine::zone_change_events::{ZoneChangeRecord, zone_change_pattern};

fn definition(id: &str, type_line: &str, rules: Vec<Value>) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{1}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules,
    }
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant", Vec::new()); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        713,
    )
    .expect("event residual test setup is valid")
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn opponents() -> Value {
    json!({ "kind": "opponentsOf", "player": controller() })
}

fn creature_filter() -> Value {
    json!({ "kind": "cardTypeContains", "value": "Creature" })
}

fn nonland_filter() -> Value {
    json!({ "kind": "not", "operand": { "kind": "cardTypeContains", "value": "Land" } })
}

fn draw_rule(event: Value) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": event,
        "effects": [{
            "kind": "drawCards",
            "player": controller(),
            "count": { "kind": "integer", "value": 1 },
        }],
    })
}

/// A permanent of `player` (its controller), owned by `owner`.
fn add(
    engine: &mut GameEngine,
    player: usize,
    owner: usize,
    id: &str,
    type_line: &str,
    rules: Vec<Value>,
) -> CardInstance {
    let mut card = card_instance(
        &format!("player-{owner}"),
        &definition(id, type_line, rules),
        0,
    );
    card.instance_id = id.to_string();
    card.controller = format!("player-{player}");
    card.printed_definition = Some(card.definition.clone());
    engine.state.players[player].battlefield.push(card.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    card
}

fn triggered(engine: &GameEngine) -> Vec<&StackObject> {
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.ability_kind.as_deref() == Some("triggeredAbility"))
        .collect()
}

#[test]
fn the_ownership_relation_of_a_zone_change_reads_the_moved_object_owner() {
    let mut engine = engine();
    let observer = add(&mut engine, 0, 0, "observer", "Creature", Vec::new());
    // `a creature you don't own dies` (the unused combination of the owner
    // filter and the dies event) and `another creature you own dies`.
    let not_owned = json!({
        "kind": "permanentDied",
        "where": creature_filter(),
        "ownership": "notOwned",
    });
    let owned = json!({
        "kind": "permanentDied",
        "where": creature_filter(),
        "ownership": "owned",
        "excludeSource": true,
    });
    assert!(triggered_rule_supported(&draw_rule(not_owned.clone())));
    assert!(triggered_rule_supported(&draw_rule(owned.clone())));
    // An unknown relation is unsupported, never ignored.
    let mut unknown = not_owned.clone();
    unknown["ownership"] = json!("borrowed");
    assert!(!triggered_rule_supported(&draw_rule(unknown)));
    let stolen = add(&mut engine, 0, 1, "stolen", "Creature", Vec::new());
    let own = add(&mut engine, 0, 0, "own", "Creature", Vec::new());
    let not_owned_pattern = zone_change_pattern(&not_owned)
        .expect("a zone-change pattern")
        .expect("a supported pattern");
    let owned_pattern = zone_change_pattern(&owned)
        .expect("a zone-change pattern")
        .expect("a supported pattern");
    assert!(
        engine.zone_change_matches(&not_owned_pattern, &death(&stolen), &observer),
        "a creature you control but don't own"
    );
    assert!(
        !engine.zone_change_matches(&not_owned_pattern, &death(&own), &observer),
        "a creature you own is not observed"
    );
    assert!(engine.zone_change_matches(&owned_pattern, &death(&own), &observer));
    assert!(!engine.zone_change_matches(&owned_pattern, &death(&stolen), &observer));
}

/// The death record of one permanent (CR 700.4).
fn death(object: &CardInstance) -> ZoneChangeRecord<'_> {
    ZoneChangeRecord {
        object,
        from: Some("battlefield"),
        to: "graveyard",
        reason: Some("destroyed"),
    }
}

fn declare_attackers(engine: &mut GameEngine, attackers: &[&str], defender: &str) {
    engine.state.combat.attackers = attackers
        .iter()
        .map(|attacker| DeclaredAttacker {
            attacker_id: attacker.to_string(),
            defender: TargetRef::Player {
                player_id: defender.to_string(),
            },
            defending_player_id: defender.to_string(),
        })
        .collect();
}

#[test]
fn unblocked_attackers_of_you_trigger_once_with_the_attacking_player_bound() {
    let mut engine = engine();
    // Coveted Jewel's shape: one or more creatures an opponent controls
    // attack you and aren't blocked.
    let event = json!({
        "kind": "attackersAttackedPlayer",
        "attackers": {"controller": opponents()},
        "attacked": controller(),
        "unblocked": true,
    });
    assert!(triggered_rule_supported(&draw_rule(event.clone())));
    add(
        &mut engine,
        0,
        0,
        "jewel",
        "Artifact",
        vec![draw_rule(event)],
    );
    add(&mut engine, 1, 1, "attacker-a", "Creature", Vec::new());
    add(&mut engine, 1, 1, "attacker-b", "Creature", Vec::new());
    engine.state.active_player = 1;
    declare_attackers(&mut engine, &["attacker-a", "attacker-b"], "player-0");
    // The declaration alone is not the unblocked occurrence.
    engine.publish_attackers_attacked_player(&["attacker-a".to_string(), "attacker-b".to_string()]);
    assert!(triggered(&engine).is_empty());
    // Every attacker blocked: no occurrence.
    let blocked = BTreeMap::from([
        ("attacker-a".to_string(), vec!["blocker".to_string()]),
        ("attacker-b".to_string(), vec!["blocker".to_string()]),
    ]);
    engine
        .publish_unblocked_triggers(&blocked)
        .expect("unblocked publication");
    assert!(triggered(&engine).is_empty());
    // One attacker left unblocked: one occurrence, `that player` is the
    // attacking player (the attacked relation is `you`).
    let one_blocked = BTreeMap::from([("attacker-a".to_string(), vec!["blocker".to_string()])]);
    engine
        .publish_unblocked_triggers(&one_blocked)
        .expect("unblocked publication");
    let fired = triggered(&engine);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].decisions["triggeringPlayerId"], json!("player-1"));
    assert_eq!(fired[0].decisions["eventObjectCount"], json!(1));
}

#[test]
fn a_superlative_attacked_player_includes_ties_unless_the_description_is_unique() {
    let mut engine = engine();
    let source = add(&mut engine, 0, 0, "greatsword", "Artifact", Vec::new());
    let most_life = json!({
        "extremum": "greatest",
        "value": {"kind": "lifeTotal", "player": {"kind": "quantifiedPlayer"}},
    });
    let alternative = json!({"anyOf": [{
        "kind": "player",
        "player": {"kind": "eachPlayer"},
        "superlative": most_life,
    }]});
    assert!(attacked_recipients_supported(&alternative));
    engine.state.players[0].life = 20;
    engine.state.players[1].life = 25;
    assert!(engine.attacked_player_superlative_holds(&most_life, "player-1", &source));
    assert!(!engine.attacked_player_superlative_holds(&most_life, "player-0", &source));
    // `or tied for most life`: every tied player is the player with the most.
    engine.state.players[0].life = 25;
    assert!(engine.attacked_player_superlative_holds(&most_life, "player-0", &source));
    let mut unique = most_life.clone();
    unique["unique"] = json!(true);
    assert!(!engine.attacked_player_superlative_holds(&unique, "player-0", &source));
}

#[test]
fn mill_observers_trigger_per_card_and_once_per_instruction() {
    let mut engine = engine();
    add(
        &mut engine,
        0,
        0,
        "per-card",
        "Creature",
        vec![draw_rule(json!({
            "kind": "cardMilled",
            "player": {"kind": "eachPlayer"},
            "where": nonland_filter(),
        }))],
    );
    add(
        &mut engine,
        0,
        0,
        "per-action",
        "Creature",
        vec![draw_rule(json!({
            "kind": "cardsMilled",
            "player": opponents(),
            "where": nonland_filter(),
        }))],
    );
    for event in [
        json!({"kind": "cardMilled", "player": controller()}),
        json!({"kind": "cardsMilled", "player": opponents(), "where": nonland_filter()}),
    ] {
        assert!(
            triggered_rule_supported(&draw_rule(event.clone())),
            "{event}"
        );
    }
    assert!(!triggered_rule_supported(&draw_rule(
        json!({"kind": "cardsMilled", "player": controller(), "count": 2})
    )));
    let land = card_instance(
        "player-1",
        &definition("milled-land", "Land", Vec::new()),
        0,
    );
    let first = card_instance(
        "player-1",
        &definition("milled-creature", "Creature", Vec::new()),
        1,
    );
    let second = card_instance(
        "player-1",
        &definition("milled-sorcery", "Sorcery", Vec::new()),
        2,
    );
    engine.publish_cards_milled("player-1", &[land.clone(), first, second]);
    let fired = triggered(&engine);
    // Two nonland cards: two per-card occurrences and one per-action one.
    assert_eq!(fired.len(), 3);
    let batch = fired
        .iter()
        .find(|object| object.card.instance_id == "per-action")
        .expect("the per-action observer triggers");
    assert_eq!(batch.decisions["eventObjectCount"], json!(2));
    assert_eq!(batch.decisions["triggeringPlayerId"], json!("player-1"));
    // A land alone matches neither observer.
    engine.state.stack.clear();
    engine.publish_cards_milled("player-1", &[land]);
    assert!(triggered(&engine).is_empty());
}

#[test]
fn cast_record_facts_match_the_kicker_and_the_casting_choice() {
    let mut engine = engine();
    let observer = add(&mut engine, 0, 0, "observer", "Enchantment", Vec::new());
    let spell = definition("kicked-spell", "Sorcery", Vec::new());
    let kicked_event =
        json!({"kind": "spellCast", "player": controller(), "where": null, "kicked": true});
    let spectacle_event = json!({
        "kind": "spellCast",
        "player": controller(),
        "where": null,
        "castChoice": {"kind": "castChoice", "choice": "alternativeCost", "mode": "spectacle"},
    });
    assert!(triggered_rule_supported(&draw_rule(kicked_event.clone())));
    assert!(triggered_rule_supported(&draw_rule(
        spectacle_event.clone()
    )));
    let mut wrong_choice = spectacle_event.clone();
    wrong_choice["castChoice"]["choice"] = json!("gift");
    assert!(!triggered_rule_supported(&draw_rule(wrong_choice)));
    let targets = BTreeMap::new();
    let matches = |event: &Value, decisions: &BTreeMap<String, Value>| {
        engine.spell_cast_matches(
            event,
            &CastEventRecord {
                caster: "player-0",
                owner: Some("player-0"),
                spell: &spell,
                decisions,
                targets: &targets,
            },
            &observer,
            CastSubject::AnySpell,
        )
    };
    let unkicked = BTreeMap::new();
    let kicked = BTreeMap::from([("kicked".to_string(), json!(true))]);
    let multikicked = BTreeMap::from([("kickerPaid:{1}{G}".to_string(), json!(true))]);
    assert!(!cast_decisions_kicked(&unkicked));
    assert!(cast_decisions_kicked(&multikicked));
    assert!(matches(&kicked_event, &kicked));
    assert!(matches(&kicked_event, &multikicked));
    assert!(!matches(&kicked_event, &unkicked));
    let spectacle = BTreeMap::from([
        ("useAlternativeCost".to_string(), json!(true)),
        ("alternativeCostMode".to_string(), json!("spectacle")),
    ]);
    assert!(matches(&spectacle_event, &spectacle));
    assert!(!matches(&spectacle_event, &kicked));
}

#[test]
fn starting_deck_origin_reads_conjuring_and_ownership() {
    let mut engine = engine();
    let observer = add(&mut engine, 0, 0, "observer", "Enchantment", Vec::new());
    let spell = definition("origin-spell", "Sorcery", Vec::new());
    let not_from = json!({
        "kind": "spellCast", "player": controller(), "where": null, "fromStartingDeck": false,
    });
    let from = json!({
        "kind": "spellCast", "player": controller(), "where": null, "fromStartingDeck": true,
    });
    assert!(triggered_rule_supported(&draw_rule(not_from.clone())));
    let targets = BTreeMap::new();
    let matches = |event: &Value, owner: &str, decisions: &BTreeMap<String, Value>| {
        engine.spell_cast_matches(
            event,
            &CastEventRecord {
                caster: "player-0",
                owner: Some(owner),
                spell: &spell,
                decisions,
                targets: &targets,
            },
            &observer,
            CastSubject::AnySpell,
        )
    };
    let printed = BTreeMap::new();
    let conjured = BTreeMap::from([("conjured".to_string(), json!(true))]);
    // A card of the controller's deck.
    assert!(!matches(&not_from, "player-0", &printed));
    assert!(matches(&from, "player-0", &printed));
    // A conjured card was created during the game.
    assert!(matches(&not_from, "player-0", &conjured));
    assert!(!matches(&from, "player-0", &conjured));
    // A card the opponent owns is not from the controller's starting deck.
    assert!(matches(&not_from, "player-1", &printed));
    assert!(!matches(&from, "player-1", &printed));
}
