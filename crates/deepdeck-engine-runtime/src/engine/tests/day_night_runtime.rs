//! Day and night (CR 732, 502.2) and the daybound/nightbound keywords
//! (CR 702.145).

use super::*;
use crate::engine::day_night::DayNight;

const WEREWOLF: &str = "werewolf";
const DAY_FACE: &str = "Village Wolf";
const NIGHT_FACE: &str = "Moonlit Wolf";

/// A transforming double-faced creature: daybound on its front face,
/// nightbound on its back face, as the card compiler tags face rules.
fn werewolf_definition() -> CardDefinition {
    let mut definition = test_definition(WEREWOLF, "Creature — Human Werewolf");
    definition.name = DAY_FACE.to_string();
    definition.rules.push(json!({
        "kind": "rulesMarker",
        "text": "Transformable card faces.",
        "transformFaces": [
            { "name": DAY_FACE, "typeLine": "Creature — Human Werewolf", "manaCost": "{1}{G}", "power": "2", "toughness": "2" },
            { "name": NIGHT_FACE, "typeLine": "Creature — Werewolf", "manaCost": "", "power": "3", "toughness": "3" },
        ],
    }));
    definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "daybound" },
        "activeFaceIndex": 0,
    }));
    definition.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "nightbound" },
        "activeFaceIndex": 1,
    }));
    definition
}

fn werewolf(engine: &GameEngine) -> &CardInstance {
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == WEREWOLF)
        .expect("the werewolf is on the battlefield")
}

fn event_count(engine: &GameEngine, kind: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == kind)
        .count()
}

/// Ends the current turn of `player` with `spells` spells cast, then starts
/// the next turn's untap-step day/night check.
fn next_turn_after(engine: &mut GameEngine, player: &str, spells: usize) {
    engine.record_event("turnStarted", Some(player.to_string()), None, json!({}));
    for _ in 0..spells {
        engine.record_event("spellCast", Some(player.to_string()), None, json!({}));
    }
    engine.state.turn_number += 1;
    engine.untap_step_day_night_check();
}

#[test]
fn daybound_and_nightbound_follow_day_and_night() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![test_instance(WEREWOLF, werewolf_definition(), "player-0")];
    assert_eq!(engine.day_night(), None);

    // CR 502.2: while it is neither day nor night, the untap check does nothing.
    next_turn_after(&mut engine, "player-1", 0);
    assert_eq!(engine.day_night(), None);

    // CR 702.145d: controlling a daybound permanent makes it day.
    engine.check_state_based_actions();
    assert_eq!(engine.day_night(), Some(DayNight::Day));
    assert_eq!(event_count(&engine, "becameDay"), 1);
    assert_eq!(werewolf(&engine).definition.name, DAY_FACE);

    // A turn with one spell keeps it day.
    next_turn_after(&mut engine, "player-0", 1);
    assert_eq!(engine.day_night(), Some(DayNight::Day));

    // CR 502.2, 702.145b: no spell last turn -> night; the daybound face transforms.
    next_turn_after(&mut engine, "player-1", 0);
    assert_eq!(engine.day_night(), Some(DayNight::Night));
    assert_eq!(werewolf(&engine).definition.name, NIGHT_FACE);
    assert_eq!(werewolf(&engine).flags.get("transformed"), Some(&true));
    assert_eq!(event_count(&engine, "permanentTransformed"), 1);

    // Night stays with one spell; two spells by that turn's player -> day.
    next_turn_after(&mut engine, "player-0", 1);
    assert_eq!(engine.day_night(), Some(DayNight::Night));
    next_turn_after(&mut engine, "player-1", 2);
    assert_eq!(engine.day_night(), Some(DayNight::Day));
    assert_eq!(werewolf(&engine).definition.name, DAY_FACE);
    assert_eq!(event_count(&engine, "permanentTransformed"), 2);

    // CR 732.2: the designation persists without any daybound permanent.
    engine.state.players[0].battlefield.clear();
    engine.check_state_based_actions();
    assert_eq!(engine.day_night(), Some(DayNight::Day));
}

#[test]
fn a_daybound_permanent_transforms_only_by_its_own_ability() {
    let mut engine = test_engine(2);
    // A control double-faced permanent without daybound or nightbound.
    let mut plain = werewolf_definition();
    plain.id = "plain".to_string();
    plain
        .rules
        .retain(|rule| value_kind(rule) != Some("keywordAbility"));
    engine.state.players[0].battlefield = vec![
        test_instance(WEREWOLF, werewolf_definition(), "player-0"),
        test_instance("plain", plain, "player-0"),
    ];
    let source = StackObject {
        id: "stack:transformer".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "transformer",
            test_definition("transformer", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([
            (
                "target-0".to_string(),
                TargetRef::Permanent {
                    instance_id: WEREWOLF.to_string(),
                },
            ),
            (
                "target-1".to_string(),
                TargetRef::Permanent {
                    instance_id: "plain".to_string(),
                },
            ),
        ]),
    };
    let effects = ["target-0", "target-1"]
        .into_iter()
        .map(|id| {
            json!({
                "kind": "transformPermanent",
                "object": { "kind": "chosenTarget", "id": id },
            })
        })
        .collect::<Vec<_>>();
    assert!(effects.iter().all(effect_supported));
    execute_effects_at_resolution_start(
        &mut engine,
        &Value::Array(effects),
        &source,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the transform instruction resolves");
    // CR 702.145b: another instruction does not transform it; the control
    // double-faced permanent does transform.
    assert_eq!(werewolf(&engine).definition.name, DAY_FACE);
    assert_eq!(event_count(&engine, "permanentTransformed"), 1);
    let plain = engine.state.players[0]
        .battlefield
        .iter()
        .find(|permanent| permanent.instance_id == "plain")
        .expect("the control permanent stays");
    assert_eq!(plain.definition.name, NIGHT_FACE);
}

#[test]
fn at_night_a_daybound_permanent_enters_transformed() {
    let mut engine = test_engine(2);
    engine.state.rule_modifiers.push(json!({
        "kind": "dayNight",
        "designation": "night",
    }));
    let mut entering = test_instance(WEREWOLF, werewolf_definition(), "player-0");
    engine.enter_transformed_at_night(&mut entering);
    assert_eq!(entering.definition.name, NIGHT_FACE);
    assert_eq!(entering.flags.get("transformed"), Some(&true));

    // A single-faced daybound permanent is not transformed (CR 702.145b).
    let mut single = test_definition("single", "Creature — Werewolf");
    single.rules.push(json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": { "kind": "daybound" },
    }));
    let mut single = test_instance("single", single, "player-0");
    engine.enter_transformed_at_night(&mut single);
    assert_eq!(single.flags.get("transformed"), None);
}
