//! Splice (CR 702.47) when the receiving spell and the spliced card both target.

use super::*;

const LEGENDS: [&str; 2] = ["first-legend", "second-legend"];

/// An Arcane instant that returns a target creature card from your graveyard,
/// and that can be spliced onto Arcane for {0}.
fn returning_arcane(id: &str) -> CardInstance {
    let mut definition = test_definition(id, "Instant - Arcane");
    definition.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [{
            "id": "targetCardOperand",
            "kind": "chooseTargets",
            "minimum": 1,
            "maximum": 1,
            "candidates": {
                "kind": "cards",
                "where": { "kind": "cardTypeContains", "value": "Creature" },
                "zone": {
                    "kind": "graveyard",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
        }]},
        "effects": [{
            "kind": "moveCards",
            "cards": { "kind": "chosenTargets", "id": "targetCardOperand" },
            "to": {
                "kind": "battlefield",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "tapped": false,
            },
        }],
    }));
    definition.rules.push(splice_onto_arcane());
    test_instance(id, definition, "player-0")
}

fn life_arcane(id: &str) -> CardInstance {
    let mut definition = test_definition(id, "Instant - Arcane");
    definition.rules.push(json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [] },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 1 },
        }],
    }));
    test_instance(id, definition, "player-0")
}

fn splice_onto_arcane() -> Value {
    json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "splice",
            "onto": { "kind": "subtypeContains", "value": "Arcane" },
            "cost": { "kind": "payMana", "manaCost": "{0}" },
        },
    })
}

fn engine_with(hand: Vec<CardInstance>, graveyard: &[&str]) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = hand;
    engine.state.players[0].graveyard = graveyard
        .iter()
        .map(|id| test_instance(id, test_definition(id, "Creature"), "player-0"))
        .collect();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn casts(engine: &GameEngine, id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some(id))
        .collect()
}

fn is_spliced(action: &LegalAction) -> bool {
    action.decisions.contains_key("splicedCards")
}

#[test]
fn a_targeting_spell_is_castable_beside_a_second_copy_that_can_be_spliced() {
    let engine = engine_with(
        vec![
            returning_arcane("cast-copy"),
            returning_arcane("other-copy"),
        ],
        &LEGENDS,
    );
    let options = casts(&engine, "cast-copy");
    assert_eq!(
        options.iter().filter(|action| !is_spliced(action)).count(),
        2,
        "the spell alone, once per target"
    );
    assert_eq!(
        options.iter().filter(|action| is_spliced(action)).count(),
        4,
        "the spliced copy chooses its own target"
    );
}

#[test]
fn a_spliced_card_keeps_the_target_it_was_declared_with() {
    let mut engine = engine_with(
        vec![
            returning_arcane("cast-copy"),
            returning_arcane("other-copy"),
        ],
        &LEGENDS,
    );
    let action = casts(&engine, "cast-copy")
        .into_iter()
        .find(|action| {
            let targets = serde_json::to_string(&action.decisions).expect("decisions serialize");
            is_spliced(action) && LEGENDS.iter().all(|id| targets.contains(id))
        })
        .expect("each half can choose a different creature card");
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the spliced spell can be cast");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("both halves resolve");
    for id in LEGENDS {
        assert!(
            engine.state.players[0]
                .battlefield
                .iter()
                .any(|card| card.instance_id == id),
            "{id} returned"
        );
    }
    assert!(
        engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "other-copy"),
        "the spliced card stays in hand"
    );
}

#[test]
fn a_splice_card_without_a_target_does_not_stop_the_receiving_spell() {
    let engine = engine_with(
        vec![life_arcane("receiving"), returning_arcane("other-copy")],
        &[],
    );
    let options = casts(&engine, "receiving");
    assert_eq!(options.len(), 1);
    assert!(!is_spliced(&options[0]), "nothing to target, so no splice");
}
