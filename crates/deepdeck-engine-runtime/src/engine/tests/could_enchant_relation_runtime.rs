//! CR 303.4a: the shared `couldEnchant` relation tests a candidate Aura's
//! printed Enchant ability against each prepared anchor still on the
//! battlefield (`an Aura card that could enchant it`).
use super::*;
use crate::engine::runtime_object_filter::ObjectFilterView;
use crate::engine::{object_relation_eval, prepared_card_atoms};

fn enchant_where(card_type: &str) -> Value {
    json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "enchant",
            "where": { "kind": "cardTypeContains", "value": card_type }
        }
    })
}

fn aura(id: &str, card_type: &str) -> CardInstance {
    let mut definition = test_definition(id, "Enchantment - Aura");
    definition.rules.push(enchant_where(card_type));
    test_instance(id, definition, "player-0")
}

fn engine_with_bear() -> GameEngine {
    let mut engine = test_engine(2);
    let mut bear = test_instance(
        "bear",
        test_definition("bear", "Creature - Bear"),
        "player-1",
    );
    engine
        .assign_new_object_incarnation(&mut bear)
        .expect("admit anchor");
    engine.state.players[1].battlefield.push(bear);
    engine
}

fn prepared(anchor_ids: &[&str]) -> Value {
    json!({
        "kind": "couldEnchant",
        "object": { "kind": "self" },
        "anchorIds": anchor_ids,
    })
}

#[test]
fn could_enchant_follows_the_candidate_enchant_restriction() {
    let engine = engine_with_bear();
    let creature_aura = aura("creature-aura", "Creature");
    let land_aura = aura("land-aura", "Land");
    let relation = prepared(&["bear"]);
    assert!(engine.eval_object_relation(&relation, ObjectFilterView::Permanent(&creature_aura)));
    assert!(!engine.eval_object_relation(&relation, ObjectFilterView::Permanent(&land_aura)));
}

#[test]
fn could_enchant_refuses_non_auras_departed_and_unprepared_anchors() {
    let engine = engine_with_bear();
    let creature_aura = aura("creature-aura", "Creature");
    let plain = test_instance("plain", test_definition("plain", "Enchantment"), "player-0");
    assert!(
        !engine.eval_object_relation(&prepared(&["bear"]), ObjectFilterView::Permanent(&plain))
    );
    assert!(!engine.eval_object_relation(
        &prepared(&["departed"]),
        ObjectFilterView::Permanent(&creature_aura)
    ));
    let unprepared = json!({ "kind": "couldEnchant", "object": { "kind": "self" } });
    assert!(!engine.eval_object_relation(&unprepared, ObjectFilterView::Permanent(&creature_aura)));
}

#[test]
fn could_enchant_is_admitted_by_relation_and_card_collection_validators() {
    let unprepared = json!({ "kind": "couldEnchant", "object": { "kind": "self" } });
    assert!(object_relation_eval::is_relation_kind("couldEnchant"));
    assert!(object_relation_eval::relation_atom_supported(&unprepared));
    assert!(prepared_card_atoms::prepared_card_atom_supported(
        &unprepared
    ));
}
