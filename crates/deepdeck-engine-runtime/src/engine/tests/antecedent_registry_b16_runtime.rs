//! Runtime proofs of the characteristic-relation anchors the antecedent
//! registry produces (batch 16): a `sharesCharacteristic` relation anchored
//! on the triggering event's object reads that object's last known name
//! once it died (CR 603.10a, 608.2h), never the card it became; and a
//! relation anchored on the spell a cast event records reads that spell on
//! the stack (CR 601.2i). The parser side is pinned by the parser fixture
//! `antecedent-registry-residuals-batch16.json`.
use super::*;

fn stack_source(card: CardInstance, controller: &str) -> StackObject {
    StackObject {
        id: format!("stack:{}", card.instance_id),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn named_card(id: &str, name: &str, type_line: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    test_instance(id, definition, owner)
}

fn shares_name(engine: &GameEngine, prepared: &Value, card: &CardInstance) -> bool {
    engine.eval_object_relation(
        prepared,
        super::super::runtime_object_filter::ObjectFilterView::Definition(
            super::super::object_predicate::DefinitionView::new(&card.definition),
        ),
    )
}

#[test]
fn a_departed_event_object_anchor_reads_its_last_known_name() {
    // Remembrance: `Whenever a nontoken creature you control dies, you may
    // search your library for a card with the same name as that creature`.
    // The dead creature was a copy named `Runeclaw Bear`; the card it
    // became in the graveyard is printed `Clone`. The relation reads the
    // name it had on the battlefield (CR 608.2h).
    let mut engine = test_engine(2);
    engine.state.players[0].graveyard = vec![named_card(
        "copy",
        "Clone",
        "Creature \u{2014} Shapeshifter",
        "player-0",
    )];
    let remembrance = named_card("remembrance", "Remembrance", "Enchantment", "player-0");
    let mut source = stack_source(remembrance, "player-0");
    source
        .decisions
        .insert("triggeringPermanentId".to_string(), json!("copy"));
    // The incarnation the event saw is gone (CR 400.7).
    source
        .decisions
        .insert("triggeringPermanentIdentity".to_string(), Value::Null);
    let atom = json!({
        "kind": "sharesCharacteristic",
        "characteristic": "name",
        "object": { "kind": "triggeringPermanent" },
    });
    assert!(super::super::object_relation_eval::relation_atom_supported(
        &atom
    ));
    // Without a recorded name the anchor keeps its explicit failure: no
    // last known information is invented from the graveyard card.
    assert!(
        engine
            .prepare_object_relation(&atom, &source, &BTreeMap::new(), &BTreeMap::new())
            .is_err(),
        "an unrecorded departed anchor is not read from the card it became"
    );
    source.decisions.insert(
        super::super::references::EVENT_OBJECT_LAST_KNOWN_NAME.to_string(),
        json!("Runeclaw Bear"),
    );
    let prepared = engine
        .prepare_object_relation(&atom, &source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the departed anchor is read as last known information");
    let same = named_card(
        "bear-2",
        "Runeclaw Bear",
        "Creature \u{2014} Bear",
        "player-0",
    );
    let clone = named_card(
        "clone-2",
        "Clone",
        "Creature \u{2014} Shapeshifter",
        "player-0",
    );
    assert!(shares_name(&engine, &prepared, &same));
    assert!(
        !shares_name(&engine, &prepared, &clone),
        "the card the object became is another object (CR 400.7)"
    );
}

#[test]
fn a_cast_event_spell_anchor_reads_the_spell_on_the_stack() {
    // Cabal Shrine: `Whenever a player casts a spell, that player discards
    // X cards, where X is the number of cards in all graveyards with the
    // same name as that spell.` The anchor is the cast spell itself, not
    // another object with a different name.
    let mut engine = test_engine(2);
    let bolt = named_card("bolt", "Lightning Bolt", "Instant", "player-1");
    engine.state.stack.push(StackObject {
        id: "stack:bolt".to_string(),
        controller: "player-1".to_string(),
        card: bolt,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let shrine = named_card("shrine", "Cabal Shrine", "Enchantment", "player-0");
    let mut source = stack_source(shrine, "player-0");
    source
        .decisions
        .insert("triggeringStackId".to_string(), json!("stack:bolt"));
    let atom = json!({
        "kind": "sharesCharacteristic",
        "characteristic": "name",
        "object": { "kind": "triggeringStackObject" },
    });
    assert!(super::super::object_relation_eval::relation_atom_supported(
        &atom
    ));
    let prepared = engine
        .prepare_object_relation(&atom, &source, &BTreeMap::new(), &BTreeMap::new())
        .expect("the cast spell anchor is read on the stack");
    let same = named_card("bolt-2", "Lightning Bolt", "Instant", "player-0");
    let other = named_card("shock", "Shock", "Instant", "player-0");
    assert!(shares_name(&engine, &prepared, &same));
    assert!(!shares_name(&engine, &prepared, &other));
    // A record without a cast spell names no anchor and fails explicitly.
    let mut unbound = source.clone();
    unbound.decisions.remove("triggeringStackId");
    assert!(
        engine
            .prepare_object_relation(&atom, &unbound, &BTreeMap::new(), &BTreeMap::new())
            .is_err()
    );
}
