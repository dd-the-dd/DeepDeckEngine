use super::*;

/// An Aura whose static grants a keyword to the enchanted permanent while
/// that permanent is a creature: the condition reads an effective card
/// type, which reads the static modifiers whose collection evaluates it.
fn conditional_aura() -> Value {
    json!({"kind":"staticAbility","source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "condition":{"kind":"objectMatchesFilter",
            "object":{"kind":"attachedPermanent","attachment":{"kind":"self"}},
            "where":{"kind":"cardTypeContains","value":"Creature"}},
        "modifiers":[{"kind":"grantKeyword","keyword":"deathtouch",
            "objects":{"kind":"attachedPermanent","attachment":{"kind":"self"}}}]})
}

fn board(holder_type: &str) -> GameEngine {
    let filler: CardDefinition = serde_json::from_value(
        json!({"id":"filler","name":"Filler","typeLine":"Artifact","rules":[]}),
    )
    .unwrap();
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 8],
                })
                .collect(),
        },
        8101,
    )
    .unwrap();
    let holder: CardDefinition = serde_json::from_value(json!({"id":"holder","name":"Holder",
        "typeLine":holder_type,"manaCost":"{2}","power":"2","toughness":"2","rules":[]}))
    .unwrap();
    let aura: CardDefinition = serde_json::from_value(json!({"id":"aura","name":"Aura",
        "typeLine":"Enchantment — Aura","manaCost":"{1}",
        "rules":[{"kind":"keywordAbility","source":{"kind":"self"},"ability":{"kind":"enchant","where":null}},
            conditional_aura()]}))
    .unwrap();
    let holder = card_instance("p0", &holder, 71);
    let mut aura = card_instance("p0", &aura, 72);
    aura.attached_to = Some(holder.instance_id.clone());
    engine.state.players[0].battlefield = vec![holder, aura];
    engine
}

fn on_small_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .expect("reading the conditional static does not overflow the stack")
}

#[test]
fn a_static_condition_over_an_effective_type_reads_without_recursing() {
    for (holder_type, granted) in [("Creature — Golem", true), ("Artifact — Equipment", false)]
    {
        let has = on_small_stack(move || {
            let engine = board(holder_type);
            let holder = engine.state.players[0].battlefield[0].clone();
            engine.permanent_has_keyword(&holder, "deathtouch")
        });
        assert_eq!(has, granted, "{holder_type}");
    }
}

/// A static ability whose condition reads the very characteristic its own
/// effect changes: "As long as this permanent is a creature, it's an
/// artifact" and "As long as this permanent is an artifact, it's a
/// creature". The condition reads the type as it stands without the
/// conditional effects being evaluated (CR 613.8b: a dependency loop is
/// applied in timestamp order, so an effect never waits on itself), so the
/// second one never makes a non-artifact a creature, and reading it never
/// recurses.
#[test]
fn a_static_condition_reading_its_own_effective_type_is_evaluated_once() {
    fn self_typing(read: &str, add: &str) -> Value {
        json!({"kind":"staticAbility","source":{"kind":"self"},
            "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
            "condition":{"kind":"objectMatchesFilter","object":{"kind":"self"},
                "where":{"kind":"cardTypeContains","value":read}},
            "modifiers":[{"kind":"addCardType","cardType":add,"objects":{"kind":"self"}}]})
    }
    let cases = [
        // Printed creature: the condition holds, the effect adds Artifact.
        ("Creature — Golem", "Creature", "Artifact", true),
        // Printed enchantment: nothing else makes it an artifact.
        ("Enchantment", "Artifact", "Creature", false),
        // Printed artifact: the condition holds, the effect adds Creature.
        ("Artifact", "Artifact", "Creature", true),
    ];
    for (printed, read, add, added) in cases {
        let has = on_small_stack(move || {
            let mut engine = board("Artifact");
            let definition: CardDefinition = serde_json::from_value(json!({"id":"looped",
                "name":"Looped","typeLine":printed,"manaCost":"{3}","power":"1","toughness":"1",
                "rules":[self_typing(read, add)]}))
            .unwrap();
            let permanent = card_instance("p0", &definition, 73);
            engine.state.players[0].battlefield = vec![permanent.clone()];
            engine.permanent_has_card_type(&permanent, add)
        });
        assert_eq!(has, added, "{printed}: reads {read}, adds {add}");
    }
}

/// Printed creatures whose static condition reads a power: name, mana cost,
/// power, toughness and Oracle text.
const READS_POWER: &[(&str, &str, &str, &str, &str)] = &[
    (
        "Lambholt Pacifist",
        "{1}{G}",
        "3",
        "3",
        "This creature can't attack unless you control a creature with power 4 or greater.",
    ),
    (
        "Tiger-Dillo",
        "{1}{R}",
        "4",
        "3",
        "This creature can't attack or block unless you control another creature with power 4 or greater.",
    ),
    (
        "Technodrome",
        "{2}",
        "3",
        "3",
        "Reach, trample\nThis creature can't attack or block unless its power is 6 or greater.",
    ),
    (
        "Karsus Depthguard",
        "{2}{R}",
        "4",
        "3",
        "Defender\nAs long as this creature's power is 5 or greater, it can attack as though it didn't have defender.",
    ),
    (
        "Drowsing Tyrannodon",
        "{1}{G}",
        "3",
        "3",
        "Defender\nAs long as you control a creature with power 4 or greater, this creature can attack as though it didn't have defender.",
    ),
    ("Bear", "{1}{G}", "2", "2", ""),
    // Not a printed card: a base power given while a condition holds.
    (
        "Grove Giant",
        "{2}{G}",
        "2",
        "2",
        "As long as you control a Forest, this creature has base power and toughness 5/5 and has flying.",
    ),
    (
        "Kird Ape",
        "{R}",
        "1",
        "1",
        "This creature gets +1/+2 as long as you control a Forest.",
    ),
];

fn printed(name: &str) -> CardDefinition {
    use crate::model::{PlayableCardInput, compile_playable_card};
    use crate::oracle::OracleCardParseRequest;
    let (_, mana, power, toughness, text) = READS_POWER.iter().find(|card| card.0 == name).unwrap();
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some(power.to_string()),
        toughness: Some(toughness.to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: "Creature — Test".to_string(),
            mana_cost: Some(mana.to_string()),
            oracle_text: Some(text.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

/// Whether `name` may attack and may block beside another creature, each
/// with that many +1/+1 counters.
fn may_attack_and_block(name: &str, counters: i32, other_counters: i32) -> (bool, bool) {
    beside(name, counters, "Bear", other_counters, |_| ())
}

/// The same beside that creature, once `set` has changed the board.
fn beside(
    name: &str,
    counters: i32,
    other: &str,
    other_counters: i32,
    set: impl FnOnce(&mut GameEngine),
) -> (bool, bool) {
    let mut engine = board("Artifact");
    let creature = |name: &str, owner: &str, number: usize, counters: i32| {
        let mut card = card_instance(owner, &printed(name), number);
        card.summoning_sick = false;
        card.counters.insert("+1/+1".to_string(), counters);
        card
    };
    let mine = creature(name, "p0", 74, counters);
    let id = mine.instance_id.clone();
    let attacker = creature("Bear", "p1", 75, 0);
    let attacking = attacker.instance_id.clone();
    engine.state.players[0].battlefield = vec![mine, creature(other, "p0", 76, other_counters)];
    engine.state.players[1].battlefield = vec![attacker];
    set(&mut engine);
    // ("another creature" knows its source by the zone it was admitted to)
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.active_player = 0;
    let attacks = engine
        .legal_attacker_actions(&BTreeSet::new())
        .iter()
        .any(|action| action.attacker_id.as_deref() == Some(id.as_str()));
    engine.state.active_player = 1;
    let blocks = engine
        .legal_blocker_actions(0, &[attacking], &BTreeSet::new(), &BTreeMap::new())
        .iter()
        .any(|action| action.blocker_id.as_deref() == Some(id.as_str()));
    (attacks, blocks)
}

/// A power is read without the conditions of the abilities that do not define
/// it (CR 613.4a, 604.3): those may read that very power, or the power of a
/// group the permanent is in.
#[test]
fn a_static_condition_over_a_power_reads_without_recursing() {
    for (name, counters, other_counters, attacks, blocks) in [
        // A creature of power 4 or greater, this one or another.
        ("Lambholt Pacifist", 0, 0, false, true),
        ("Lambholt Pacifist", 1, 0, true, true),
        ("Lambholt Pacifist", 0, 2, true, true),
        // Another one: its own power of 4 is not enough.
        ("Tiger-Dillo", 0, 0, false, false),
        ("Tiger-Dillo", 0, 2, true, true),
        // Its own power.
        ("Technodrome", 2, 4, false, false),
        ("Technodrome", 3, 0, true, true),
        ("Karsus Depthguard", 0, 4, false, true),
        ("Karsus Depthguard", 1, 0, true, true),
        ("Drowsing Tyrannodon", 0, 0, false, true),
        ("Drowsing Tyrannodon", 0, 2, true, true),
    ] {
        let may = on_small_stack(move || may_attack_and_block(name, counters, other_counters));
        assert_eq!(
            may,
            (attacks, blocks),
            "{name} with {counters} counters, beside a Bear with {other_counters}"
        );
    }
}

/// A condition sees the power another conditional ability gives while
/// its controller has a Forest: a base power of five, or one more.
#[test]
fn a_static_condition_sees_a_power_another_condition_gives() {
    let forest = |engine: &mut GameEngine| {
        let forest: CardDefinition = serde_json::from_value(json!({"id":"forest","name":"Forest",
            "typeLine":"Basic Land — Forest","rules":[]}))
        .unwrap();
        let land = card_instance("p0", &forest, 77);
        engine.state.players[0].battlefield.push(land);
    };
    let sets: [(&str, i32, fn(&mut GameEngine), bool); 4] = [
        ("Grove Giant", 0, |_| (), false),
        ("Grove Giant", 0, forest, true),
        ("Kird Ape", 2, |_| (), false),
        ("Kird Ape", 2, forest, true),
    ];
    let mut wrong = vec![];
    for (other, counters, set, holds) in sets {
        for name in ["Lambholt Pacifist", "Drowsing Tyrannodon", "Tiger-Dillo"] {
            let (attacks, blocks) = on_small_stack(move || beside(name, 0, other, counters, set));
            if attacks != holds || name == "Tiger-Dillo" && blocks != holds {
                wrong.push((name, other, holds, attacks, blocks));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
