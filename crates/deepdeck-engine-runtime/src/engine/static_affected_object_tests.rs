//! Static amounts read per affected object, and union subjects (CR 611.3a,
//! 613.4c, 604.1): `other` excludes the modified creature itself, and a
//! permanent in two coordinated subjects is modified once.
use super::*;

fn definition(id: &str, type_line: &str, rules: Vec<Value>) -> CardDefinition {
    CardDefinition {
        id: id.into(),
        name: id.into(),
        type_line: type_line.into(),
        mana_cost: String::new(),
        power: Some("1".into()),
        toughness: Some("1".into()),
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
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant", vec![]); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7331,
    )
    .unwrap()
}

fn add(engine: &mut GameEngine, player: usize, id: &str, type_line: &str, rules: Vec<Value>) {
    let card = card_instance(
        &format!("player-{player}"),
        &definition(id, type_line, rules),
        engine.state.players[player].battlefield.len() + 100 + player * 50,
    );
    engine.state.players[player].battlefield.push(card);
    engine.admit_explicit_test_fixture_objects().unwrap();
}

fn power_of(engine: &GameEngine, id: &str) -> i32 {
    let card = engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.definition.id == id)
        .unwrap()
        .clone();
    engine.current_power(&card)
}

fn static_rule(modifier: Value) -> Value {
    json!({"kind":"staticAbility","source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[modifier]})
}

fn creatures() -> Value {
    json!({"kind":"cardTypeContains","value":"Creature"})
}

/// `Creatures get +1/+1 for each other creature on the battlefield that
/// shares a creature type with it.` without the relation: each creature
/// counts every creature except itself.
fn each_other_creature_bonus() -> Value {
    let count = json!({"kind":"countPermanents","where":creatures(),"allPlayers":true,
        "excludeAffectedObject":true});
    static_rule(json!({"kind":"modifyPowerToughness",
        "objects":{"kind":"permanents","where":creatures()},
        "power":count,"toughness":count}))
}

#[test]
fn an_each_other_count_excludes_each_affected_creature_itself() {
    let mut e = engine();
    add(
        &mut e,
        0,
        "anthem",
        "Artifact",
        vec![each_other_creature_bonus()],
    );
    add(&mut e, 0, "bear", "Creature", vec![]);
    add(&mut e, 0, "elf", "Creature", vec![]);
    add(&mut e, 1, "rival", "Creature", vec![]);
    // Three creatures: each counts the two others, never itself.
    for id in ["bear", "elf", "rival"] {
        assert_eq!(power_of(&e, id), 3, "{id}");
    }
}

#[test]
fn an_each_other_count_does_not_subtract_an_object_outside_its_scope() {
    // `for each other creature you control`: an opposing creature is not
    // counted, so nothing is subtracted for it.
    let mut e = engine();
    let count = json!({"kind":"countPermanents","where":creatures(),
        "excludeAffectedObject":true});
    add(
        &mut e,
        0,
        "anthem",
        "Artifact",
        vec![static_rule(json!({"kind":"modifyPowerToughness",
            "objects":{"kind":"permanents","where":creatures()},
            "power":count,"toughness":{"kind":"integer","value":0}}))],
    );
    add(&mut e, 0, "bear", "Creature", vec![]);
    add(&mut e, 0, "elf", "Creature", vec![]);
    add(&mut e, 1, "rival", "Creature", vec![]);
    assert_eq!(power_of(&e, "bear"), 2);
    assert_eq!(power_of(&e, "rival"), 3);
}

fn skeletons_and_other_zombies_you_control() -> Value {
    json!({"kind":"union","selectors":[
        {"kind":"permanents","controller":{"kind":"controllerOf","object":{"kind":"self"}},
         "where":{"kind":"subtypeContains","value":"Skeleton"}},
        {"kind":"permanents","controller":{"kind":"controllerOf","object":{"kind":"self"}},
         "where":{"kind":"subtypeContains","value":"Zombie"},"excludeSource":true}]})
}

#[test]
fn a_union_subject_modifies_an_object_in_both_members_once_and_not_its_source() {
    // Death Baron: `Skeletons you control and other Zombies you control get
    // +1/+1 and have deathtouch.`
    let mut e = engine();
    add(
        &mut e,
        0,
        "baron",
        "Creature \u{2014} Zombie Wizard",
        vec![static_rule(json!({"kind":"modifyPowerToughness",
            "objects":skeletons_and_other_zombies_you_control(),
            "power":{"kind":"integer","value":1},"toughness":{"kind":"integer","value":1}}))],
    );
    add(
        &mut e,
        0,
        "both",
        "Creature \u{2014} Zombie Skeleton",
        vec![],
    );
    add(&mut e, 0, "skeleton", "Creature \u{2014} Skeleton", vec![]);
    add(&mut e, 0, "zombie", "Creature \u{2014} Zombie", vec![]);
    add(&mut e, 0, "elf", "Creature \u{2014} Elf", vec![]);
    add(
        &mut e,
        1,
        "rival",
        "Creature \u{2014} Zombie Skeleton",
        vec![],
    );
    assert_eq!(power_of(&e, "both"), 2);
    assert_eq!(power_of(&e, "skeleton"), 2);
    assert_eq!(power_of(&e, "zombie"), 2);
    assert_eq!(power_of(&e, "baron"), 1);
    assert_eq!(power_of(&e, "elf"), 1);
    assert_eq!(power_of(&e, "rival"), 1);
}

#[test]
fn union_and_affected_object_readers_are_gated_by_modifier() {
    let union = skeletons_and_other_zombies_you_control();
    assert!(battlefield_static_modifier_supported(
        &json!({"kind":"modifyPowerToughness","objects":union,
            "power":{"kind":"integer","value":1},"toughness":{"kind":"integer","value":1}})
    ));
    // A one-member union is not a coordination.
    assert!(!battlefield_static_modifier_supported(
        &json!({"kind":"modifyPowerToughness",
            "objects":{"kind":"union","selectors":[{"kind":"self"}]},
            "power":{"kind":"integer","value":1},"toughness":{"kind":"integer","value":1}})
    ));
    // The P/T bonus and the base P/T (layer 7b, CR 613.4b) evaluate an
    // amount for each affected object.
    let count = json!({"kind":"countPermanents","where":creatures(),
        "excludeAffectedObject":true});
    assert!(battlefield_static_modifier_supported(
        &json!({"kind":"setBasePowerToughness",
            "objects":{"kind":"permanents","where":creatures()},
            "power":count,"toughness":count})
    ));
    // The affected object replaces the source exclusion; both is malformed.
    let both = json!({"kind":"countPermanents","where":creatures(),
        "excludeAffectedObject":true,"excludeSource":true});
    assert!(!affected_object_amount_supported(&both));
}
