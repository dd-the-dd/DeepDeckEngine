//! Runtime proofs of the batch 24 object-query series and the spell-cast
//! single-target relation. Each real card is parsed from its Oracle text and
//! certified executable; the matcher proofs run the parsed cast event against
//! concrete cast records.
//!
//! - `targets only a single PERMANENT` (CR 115.1): exactly one distinct target
//!   object, counting an object chosen for several target words once.
//! - `with mana value 4, 5, or 6` (CR 202.3): a closed literal series is a
//!   union of equality comparisons on the cast spell.
use super::*;

use crate::engine::cast_events::{CastEventRecord, CastSubject};

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn cast_event(rules: &[Value]) -> Value {
    rules
        .iter()
        .filter(|rule| value_kind(rule) == Some("triggeredAbility"))
        .map(|rule| rule["event"].clone())
        .find(|event| value_kind(event) == Some("spellCast"))
        .expect("a spell-cast trigger")
}

fn permanent(instance_id: &str) -> TargetRef {
    TargetRef::Permanent {
        instance_id: instance_id.to_string(),
    }
}

#[test]
fn leyline_of_resonance_copies_only_a_spell_with_a_single_own_creature_target() {
    let rules = parsed_rules(
        "Leyline of Resonance",
        "Enchantment",
        "If this card is in your opening hand, you may begin the game with it on the battlefield.\nWhenever you cast an instant or sorcery spell that targets only a single creature you control, copy that spell. You may choose new targets for the copy.",
    );
    let event = cast_event(&rules);
    assert_eq!(event["targets"]["single"], json!(true), "{event:#}");
    assert_eq!(event["targets"]["only"], json!(true), "{event:#}");

    let mut engine = test_engine(2);
    let observer = test_instance(
        "leyline",
        test_definition("leyline", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![
        observer.clone(),
        test_instance("bear", test_definition("bear", "Creature"), "player-0"),
        test_instance("wolf", test_definition("wolf", "Creature"), "player-0"),
    ];
    engine.state.players[1].battlefield = vec![test_instance(
        "ogre",
        test_definition("ogre", "Creature"),
        "player-1",
    )];
    let spell = test_definition("giant-growth", "Instant");
    let decisions = BTreeMap::new();
    let matches = |targets: &[TargetRef]| {
        let targets = targets
            .iter()
            .enumerate()
            .map(|(index, target)| (format!("target-{index}"), target.clone()))
            .collect::<BTreeMap<_, _>>();
        engine.spell_cast_matches(
            &event,
            &CastEventRecord {
                caster: "player-0",
                owner: Some("player-0"),
                spell: &spell,
                decisions: &decisions,
                targets: &targets,
            },
            &observer,
            CastSubject::AnySpell,
        )
    };
    assert!(matches(&[permanent("bear")]));
    // One object chosen for two target words is still a single target.
    assert!(matches(&[permanent("bear"), permanent("bear")]));
    assert!(!matches(&[permanent("bear"), permanent("wolf")]));
    assert!(!matches(&[permanent("ogre")]));
    assert!(!matches(&[]));
}

#[test]
fn kozileks_unsealing_reads_a_closed_mana_value_series() {
    let rules = parsed_rules(
        "Kozilek's Unsealing",
        "Enchantment",
        "Devoid (This card has no color.)\nWhenever you cast a creature spell with mana value 4, 5, or 6, create two 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\nWhenever you cast a creature spell with mana value 7 or greater, draw three cards.",
    );
    let event = cast_event(&rules);
    let mut engine = test_engine(2);
    let observer = test_instance(
        "unsealing",
        test_definition("unsealing", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(observer.clone());
    let decisions = BTreeMap::new();
    let targets = BTreeMap::new();
    let matches = |mana_cost: &str| {
        let mut spell = test_definition("beast", "Creature");
        spell.mana_cost = mana_cost.to_string();
        engine.spell_cast_matches(
            &event,
            &CastEventRecord {
                caster: "player-0",
                owner: Some("player-0"),
                spell: &spell,
                decisions: &decisions,
                targets: &targets,
            },
            &observer,
            CastSubject::AnySpell,
        )
    };
    assert!(matches("{3}{G}"));
    assert!(matches("{4}{G}"));
    assert!(matches("{5}{G}"));
    assert!(!matches("{2}{G}"));
    assert!(!matches("{6}{G}"));
}
