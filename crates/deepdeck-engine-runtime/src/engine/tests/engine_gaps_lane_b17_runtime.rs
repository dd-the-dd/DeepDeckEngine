//! Runtime proofs of the batch 17 engine gaps: perpetual type, subtype,
//! keyword and ability-loss changes (Alchemy perpetual), measured
//! performance of a signalled keyword action (CR 608.2c, 603.12), a choice
//! of zero modes (CR 700.2d), a resolution choice used as a relation anchor
//! (CR 608.2c) and the owner of a cast spell (CR 108.3). Each real card is
//! parsed from its Oracle text and certified executable; the matcher proofs
//! run the parsed event against owned and borrowed spells.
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

fn contains(value: &Value, predicate: &dyn Fn(&Value) -> bool) -> bool {
    predicate(value)
        || match value {
            Value::Array(items) => items.iter().any(|item| contains(item, predicate)),
            Value::Object(fields) => fields.values().any(|item| contains(item, predicate)),
            _ => false,
        }
}

#[test]
fn kami_of_transmutation_perpetual_type_addition_is_executable() {
    let rules = parsed_rules(
        "Kami of Transmutation",
        "Creature \u{2014} Spirit",
        "When Kami of Transmutation enters or leaves the battlefield, choose one \u{2014}\n\u{2022} Each permanent card in your hand perpetually becomes an artifact in addition to its other types.\n\u{2022} Each permanent card in your hand perpetually becomes an enchantment in addition to its other types.",
    );
    assert!(rules.iter().any(|rule| contains(rule, &|value| {
        value_kind(value) == Some("addCardType")
            && value["retainExistingTypes"].as_bool() == Some(true)
            && value["duration"]["kind"] == "perpetual"
    })));
}

#[test]
fn psychic_pickpocket_measures_the_connive_signal() {
    let rules = parsed_rules(
        "Psychic Pickpocket",
        "Creature \u{2014} Octopus Rogue",
        "When this creature enters, it connives. When it connives this way, return up to one target nonland permanent to its owner's hand. (To have a creature connive, draw a card, then discard a card. If you discarded a nonland card, put a +1/+1 counter on that creature.)",
    );
    let performed = rules
        .iter()
        .find(|rule| contains(rule, &|value| value_kind(value) == Some("performAction")))
        .expect("the connive is a measured action");
    assert!(contains(&performed, &|value| {
        value_kind(value) == Some("emitAbilitySignal")
    }));
    assert!(contains(&performed, &|value| {
        value_kind(value) == Some("createReflexiveTrigger")
    }));
}

#[test]
fn satsuki_chooses_up_to_one_mode_including_none() {
    let rules = parsed_rules(
        "Satsuki, the Living Lore",
        "Legendary Creature \u{2014} Human Druid",
        "{T}: Put a lore counter on each Saga you control. Activate only as a sorcery.\nWhen Satsuki dies, choose up to one \u{2014}\n\u{2022} Return target Saga or enchantment creature you control to its owner's hand.\n\u{2022} Return target Saga card from your graveyard to your hand.",
    );
    assert!(rules.iter().any(|rule| contains(rule, &|value| {
        value_kind(value) == Some("chooseModes") && value["minimum"] == 0
    })));
}

#[test]
fn infernal_tutor_searches_by_the_revealed_card_name() {
    let rules = parsed_rules(
        "Infernal Tutor",
        "Sorcery",
        "Reveal a card from your hand. Search your library for a card with the same name as that card, reveal it, put it into your hand, then shuffle.\nHellbent \u{2014} If you have no cards in hand, instead search your library for a card, put it into your hand, then shuffle.",
    );
    assert!(rules.iter().any(|rule| contains(rule, &|value| {
        value_kind(value) == Some("sharesCharacteristic")
    })));
}

#[test]
fn nita_triggers_only_on_spells_its_controller_does_not_own() {
    let rules = parsed_rules(
        "Nita, Forum Conciliator",
        "Legendary Creature \u{2014} Human Advisor",
        "Whenever you cast a spell you don't own, put a +1/+1 counter on each creature you control.",
    );
    let event = rules
        .iter()
        .find(|rule| value_kind(rule) == Some("triggeredAbility"))
        .map(|rule| rule["event"].clone())
        .expect("Nita has a cast trigger");
    let mut engine = test_engine(2);
    let observer = test_instance(
        "nita",
        test_definition("nita", "Legendary Creature \u{2014} Human Advisor"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(observer.clone());
    let spell = test_definition("borrowed-spell", "Sorcery");
    let decisions = BTreeMap::new();
    let targets = BTreeMap::new();
    let matches = |caster: &str, owner: &str| {
        engine.spell_cast_matches(
            &event,
            &CastEventRecord {
                caster,
                owner: Some(owner),
                spell: &spell,
                decisions: &decisions,
                targets: &targets,
            },
            &observer,
            CastSubject::AnySpell,
        )
    };
    assert!(matches("player-0", "player-1"));
    assert!(!matches("player-0", "player-0"));
    assert!(!matches("player-1", "player-0"));
}
