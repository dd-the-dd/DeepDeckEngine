//! Entry continuations (CR 614.1c, 603.12) as the parser lowers them: a
//! conditional sentence folded into the same entry replacement, and the
//! reflexive ability an optional graveyard copy creates.

use super::super::super::*;

struct FirstOption;
impl DecisionProvider for FirstOption {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn definition(id: &str, types: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": types, "manaCost": "",
        "power": "1", "toughness": "1",
    }))
    .unwrap()
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Basic Land — Island"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        603,
    )
    .unwrap()
}

fn x() -> Value {
    json!({ "kind": "decisionResult", "decisionId": "xValue" })
}

/// `This creature enters with a number of stun counters on it equal to
/// three minus X. If X is 2 or less, it enters tapped.`
fn slumbering_trudge() -> CardInstance {
    let mut definition = definition("trudge", "Creature — Plant Beast");
    definition.rules = vec![json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "replacement": [
            {
                "kind": "putEnteringCounters",
                "counter": "stun",
                "count": {
                    "kind": "subtract",
                    "left": { "kind": "integer", "value": 3 },
                    "right": x(),
                },
            },
            {
                "kind": "conditional",
                "condition": {
                    "kind": "compare",
                    "operator": "<=",
                    "left": x(),
                    "right": { "kind": "integer", "value": 2 },
                },
                "then": [{ "kind": "setEnteringState", "tapped": true }],
                "else": [],
            },
        ],
    })];
    card_instance("player-0", &definition, 50)
}

fn enter_with_x(engine: &mut GameEngine, card: &mut CardInstance, x: i64) {
    engine
        .apply_enter_replacements_with_decisions(
            card,
            &mut FirstOption,
            &BTreeMap::from([("xValue".to_string(), json!(x))]),
        )
        .expect("the entry replacement applies");
}

#[test]
fn the_lowered_continuation_rules_are_supported() {
    for card in [slumbering_trudge(), superior_spider_man()] {
        assert!(
            card.definition
                .printed_rules()
                .iter()
                .all(replacement_rule_supported)
        );
    }
}

#[test]
fn a_small_x_enters_tapped_with_the_remaining_stun_counters() {
    let mut engine = engine();
    let mut trudge = slumbering_trudge();
    enter_with_x(&mut engine, &mut trudge, 1);
    assert!(trudge.tapped);
    assert_eq!(trudge.counters.get("stun"), Some(&2));
}

#[test]
fn a_large_x_enters_untapped_without_stun_counters() {
    let mut engine = engine();
    let mut trudge = slumbering_trudge();
    enter_with_x(&mut engine, &mut trudge, 3);
    assert!(!trudge.tapped);
    assert_eq!(trudge.counters.get("stun").copied().unwrap_or(0), 0);
}

/// `You may have this creature enter as a copy of any creature card in a
/// graveyard, except its name is Superior Spider-Man and it's a 4/4 Spider
/// Human Hero in addition to its other types. When you do, exile that card.`
fn superior_spider_man() -> CardInstance {
    let mut definition = definition(
        "Superior Spider-Man",
        "Legendary Creature — Spider Human Hero",
    );
    let chosen = json!({ "kind": "decisionResult", "decisionId": "graveyardEntryCopy" });
    definition.rules = vec![json!({
        "kind": "replacementEffect",
        "source": { "kind": "self" },
        "event": { "kind": "wouldEnterBattlefield", "object": { "kind": "self" } },
        "decisions": [{
            "id": "graveyardEntryCopy",
            "kind": "chooseGraveyardCard",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
            "optional": true,
        }],
        "replacement": [
            {
                "kind": "copyEnteringGraveyardCard",
                "decisionId": "graveyardEntryCopy",
                "name": "Superior Spider-Man",
                "basePower": { "kind": "integer", "value": 4 },
                "baseToughness": { "kind": "integer", "value": 4 },
                "addTypes": ["Spider", "Human", "Hero"],
            },
            {
                "kind": "conditional",
                "condition": { "kind": "selectionNotEmpty", "selection": chosen.clone() },
                "then": [{
                    "kind": "createReflexiveTrigger",
                    "source": { "kind": "self" },
                    "controller": { "kind": "controllerOf", "object": { "kind": "self" } },
                    "eventCards": chosen,
                    "ability": {
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "event": { "kind": "reflexiveTriggerCreated", "object": { "kind": "self" } },
                        "effects": [{
                            "kind": "moveCards",
                            "cards": { "kind": "triggeringCard" },
                            // The parser's destination: the moved card's
                            // owner's exile (CR 400.3).
                            "to": {
                                "kind": "exile",
                                "player": { "kind": "ownerOf", "object": { "kind": "candidate" } },
                                "faceDown": false,
                            },
                        }],
                    },
                }],
                "else": [],
            },
        ],
    })];
    card_instance("player-0", &definition, 60)
}

fn graveyard_wizard(engine: &mut GameEngine) -> String {
    let mut wizard = definition("wizard", "Creature — Wizard");
    wizard.power = Some("1".into());
    wizard.toughness = Some("3".into());
    wizard.rules = vec![json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "flying" },
    })];
    let card = card_instance("player-1", &wizard, 61);
    let id = card.instance_id.clone();
    engine.state.players[1].graveyard.push(card);
    engine.admit_explicit_test_fixture_objects().unwrap();
    id
}

fn copy_from_graveyard(engine: &mut GameEngine, chosen: &str) -> CardInstance {
    let mut spider = superior_spider_man();
    engine
        .apply_enter_replacements_with_decisions(
            &mut spider,
            &mut FirstOption,
            &BTreeMap::from([("graveyardEntryCopy".to_string(), json!([chosen]))]),
        )
        .expect("the copy replacement applies");
    spider
}

#[test]
fn the_copy_is_a_four_four_with_the_copied_abilities_and_its_reflexive_ability_waits() {
    let mut engine = engine();
    let wizard = graveyard_wizard(&mut engine);
    let spider = copy_from_graveyard(&mut engine, &wizard);
    assert_eq!(spider.definition.name, "Superior Spider-Man");
    assert_eq!(spider.definition.power.as_deref(), Some("4"));
    assert_eq!(spider.definition.toughness.as_deref(), Some("4"));
    assert!(type_line_contains(&spider.definition.type_line, "Wizard"));
    assert!(type_line_contains(&spider.definition.type_line, "Spider"));
    assert!(
        spider
            .definition
            .printed_rules()
            .iter()
            .any(|rule| rule["ability"]["kind"] == "flying")
    );
    // The card stays in its graveyard until the reflexive ability resolves.
    assert!(
        engine.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.instance_id == wizard)
    );
    assert_eq!(engine.state.stack.len(), 1);
    engine.resolve_top_stack(&mut FirstOption).unwrap();
    assert!(engine.state.players[1].graveyard.is_empty());
    assert!(
        engine.state.players[1]
            .exile
            .iter()
            .any(|card| card.instance_id == wizard)
    );
}

#[test]
fn the_reflexive_exile_does_nothing_once_the_copied_card_left_its_graveyard() {
    let mut engine = engine();
    let wizard = graveyard_wizard(&mut engine);
    copy_from_graveyard(&mut engine, &wizard);
    let card = engine.state.players[1].graveyard.pop().unwrap();
    engine.state.players[1].hand.push(card);
    engine.resolve_top_stack(&mut FirstOption).unwrap();
    assert!(engine.state.players[1].exile.is_empty());
    assert!(
        engine.state.players[1]
            .hand
            .iter()
            .any(|card| card.instance_id == wizard)
    );
}

#[test]
fn declining_the_copy_creates_no_reflexive_ability() {
    let mut engine = engine();
    graveyard_wizard(&mut engine);
    let mut spider = superior_spider_man();
    engine
        .apply_enter_replacements_with_decisions(
            &mut spider,
            &mut FirstOption,
            &BTreeMap::from([("graveyardEntryCopy".to_string(), json!([]))]),
        )
        .expect("a declined copy applies nothing");
    assert!(engine.state.stack.is_empty());
    assert_eq!(spider.definition.power.as_deref(), Some("1"));
}
