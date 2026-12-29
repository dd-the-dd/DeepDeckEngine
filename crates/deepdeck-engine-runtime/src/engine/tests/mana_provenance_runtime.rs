//! Runtime proofs of `mana from a Treasure was spent to cast it` (CR 106.3,
//! 601.2h), from the rules real Oracle text parses to.
use super::parsed_card_support::{parsed_rules, permanent, put_permanent};
use super::*;

const TREASURE: &str = "{T}, Sacrifice this token: Add one mana of any color.";
const HEXBLADE: &str = "When this creature enters, if mana from a Treasure was spent to cast it, you draw a card and you lose 1 life.";

fn unit(symbol: &str, producer: Option<&CardInstance>) -> FloatingMana {
    let mut attributes = None;
    if let Some(producer) = producer {
        mana_provenance::mark_unit_attributes(&mut attributes, producer);
    }
    FloatingMana {
        symbol: symbol.to_string(),
        spend_restriction: attributes,
    }
}

fn treasure_and_island() -> (GameEngine, CardInstance, CardInstance) {
    let mut engine = test_engine(2);
    put_permanent(
        &mut engine,
        0,
        "treasure",
        "Token Artifact \u{2014} Treasure",
        parsed_rules("Treasure", "Token Artifact \u{2014} Treasure", "", TREASURE),
    );
    put_permanent(
        &mut engine,
        0,
        "island",
        "Basic Land \u{2014} Island",
        Vec::new(),
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let treasure = permanent(&engine, "treasure").expect("a Treasure").clone();
    let island = permanent(&engine, "island").expect("an Island").clone();
    (engine, treasure, island)
}

/// The spent record of a payment out of `pool`, all of it spent.
fn spent(engine: &mut GameEngine, pool: Vec<FloatingMana>) -> BTreeMap<String, Value> {
    let indices = (0..pool.len()).collect::<Vec<_>>();
    engine.state.players[0].mana_pool = pool;
    let action = LegalAction {
        id: "cast:hexblade".to_string(),
        kind: ActionKind::CastSpell,
        player_id: "player-0".to_string(),
        label: "Cast Hired Hexblade".to_string(),
        card_instance_id: Some("hexblade".to_string()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    };
    let first = engine.state.events.len();
    engine.publish_pool_mana_provenance(0, &action, &indices);
    let mut decisions = BTreeMap::from([("manaPoolPayment".to_string(), json!(indices))]);
    engine.record_cast_mana_provenance(first, &action, &mut decisions);
    decisions
}

#[test]
fn only_a_treasure_marks_the_mana_it_adds() {
    let (_, treasure, island) = treasure_and_island();
    assert!(unit("B", Some(&island)).spend_restriction.is_none());
    let marked = unit("B", Some(&treasure));
    assert!(mana_retention::unit_attributes_only(
        marked.spend_restriction.as_ref().expect("an attribute")
    ));
}

#[test]
fn the_cast_record_counts_the_mana_of_treasures_apart() {
    let (mut engine, treasure, island) = treasure_and_island();
    let count = |decisions: &BTreeMap<String, Value>| {
        mana_provenance::counted_from_decisions(decisions, "from:Treasure")
    };
    let pool = vec![unit("B", Some(&treasure)), unit("U", Some(&island))];
    assert_eq!(count(&spent(&mut engine, pool)), Some(1));
    let pool = vec![unit("B", None), unit("U", Some(&island))];
    assert_eq!(count(&spent(&mut engine, pool)), Some(0));
}

#[test]
fn the_permanent_remembers_the_treasure_spent_to_cast_it() {
    let (mut engine, treasure, island) = treasure_and_island();
    let rules = parsed_rules(
        "Hired Hexblade",
        "Creature \u{2014} Elf Warlock",
        "{1}{B}",
        HEXBLADE,
    );
    assert!(
        rules[0].to_string().contains("producedBySubtype"),
        "{rules:#?}"
    );
    let amount = json!({
        "kind": "manaSpentToCast",
        "spell": { "kind": "self" },
        "producedBySubtype": "Treasure",
    });
    for (producer, expected) in [(&treasure, 1), (&island, 0)] {
        let decisions = spent(&mut engine, vec![unit("B", Some(producer))]);
        let mut hexblade = treasure.clone();
        hexblade.instance_id = "hexblade".to_string();
        hexblade.flags.insert("wasCast".to_string(), true);
        mana_payment::record_mana_spent_flags(&mut hexblade.flags, &decisions);
        assert_eq!(
            engine.mana_spent_to_cast(&amount, Some(&hexblade), &BTreeMap::new()),
            Some(expected)
        );
    }
}
