//! Runtime proofs of the batch 18 engine gaps: card-zone observers of a
//! plane in the command zone and of cards in a graveyard (CR 113.6), the
//! first discard of each turn (one occurrence per discard action), a
//! one-or-more sacrifice batch (CR 603.2c) and an attack by the attacker's
//! own commander (CR 903.3). Each real card is parsed from its Oracle text
//! and certified executable; the observer proofs read the parsed events
//! through the shared card-zone allowlist.
use super::*;

use super::super::zone_of_function::card_zone_event_observed;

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

fn card_zone_rule<'a>(rules: &'a [Value], zone: &str) -> &'a Value {
    rules
        .iter()
        .find(|rule| rule["triggerZone"] == zone)
        .unwrap_or_else(|| panic!("a rule functioning from {zone}: {rules:#?}"))
}

fn observed_from_card_zone(rule: &Value) -> bool {
    triggered_event_variants(&rule["event"])
        .iter()
        .all(|event| card_zone_event_observed(event))
}

#[test]
fn takenuma_departure_observer_functions_from_the_command_zone() {
    let rules = parsed_rules(
        "Takenuma",
        "Plane \u{2014} Kamigawa",
        "Whenever a creature leaves the battlefield, its controller draws a card.\nWhenever chaos ensues, return target creature card from your graveyard to your hand.",
    );
    // The departure is the generic look-back move pattern out of the
    // battlefield (CR 603.10a), not the self-departure kind.
    let departure = rules
        .iter()
        .find(|rule| {
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| {
                    event["lemma"] == "move"
                        && event["from"] == "battlefield"
                        && event.get("to").is_none()
                })
        })
        .expect("a departure observer");
    assert_eq!(departure["triggerZone"], "command", "{departure:#}");
    assert!(observed_from_card_zone(departure), "{departure:#}");
}

#[test]
fn blood_operative_surveil_observer_functions_from_the_graveyard() {
    let rules = parsed_rules(
        "Blood Operative",
        "Creature \u{2014} Vampire Assassin",
        "Lifelink\nWhen this creature enters, you may exile target card from a graveyard.\nWhenever you surveil, if this card is in your graveyard, you may pay 3 life. If you do, return this card to your hand.",
    );
    assert!(observed_from_card_zone(card_zone_rule(&rules, "graveyard")));
}

#[test]
fn killians_confidence_combat_damage_batch_functions_from_the_graveyard() {
    let rules = parsed_rules(
        "Killian's Confidence",
        "Sorcery",
        "Target creature gets +1/+1 until end of turn. Draw a card.\nWhenever one or more creatures you control deal combat damage to a player, you may pay {W/B}. If you do, return this card from your graveyard to your hand.",
    );
    assert!(observed_from_card_zone(card_zone_rule(&rules, "graveyard")));
}

#[test]
fn a_self_departure_is_never_observed_from_a_card_zone() {
    // The departing permanent is the observer: once it left, it is a new
    // object (CR 400.7), so no card-zone publication reads it.
    let self_departure = json!({
        "kind": "permanentLeftBattlefield",
        "object": {"kind": "self"}
    });
    assert!(!card_zone_event_observed(&self_departure));
}

#[test]
fn rielle_first_discard_each_turn_is_an_occurrence_history() {
    let rules = parsed_rules(
        "Rielle, the Everwise",
        "Legendary Creature \u{2014} Human Wizard",
        "Rielle, the Everwise gets +1/+0 for each instant and sorcery card in your graveyard.\nWhenever you discard one or more cards for the first time each turn, draw that many cards.",
    );
    let discard = rules
        .iter()
        .find(|rule| rule["event"]["kind"] == "cardsDiscarded")
        .expect("a discard observer");
    assert_eq!(discard["event"]["firstTimeEachTurn"], json!(true));
    assert!(
        super::super::previous_turn_events::first_occurrence_event_supported(&discard["event"])
    );
}

#[test]
fn a_filtered_first_discard_has_no_occurrence_history() {
    // An earlier unmatched discard could not be told apart from the first
    // matching one: the history records players and objects only.
    let filtered = json!({
        "kind": "cardsDiscarded",
        "player": {"kind": "controller"},
        "where": {"kind": "cardType", "value": "creature"},
        "firstTimeEachTurn": true
    });
    assert!(!super::super::previous_turn_events::first_occurrence_event_supported(&filtered));
}

#[test]
fn forge_boss_sacrifice_batch_is_executable() {
    let rules = parsed_rules(
        "Forge Boss",
        "Creature \u{2014} Human Warrior",
        "Whenever you sacrifice one or more other creatures, this creature deals 2 damage to each opponent. This ability triggers only once each turn.",
    );
    assert_eq!(rules[0]["event"]["aggregation"], json!("oneOrMore"));
    assert_eq!(rules[0]["event"]["excludeSource"], json!(true));
}

#[test]
fn commander_attack_reads_the_attackers_owner() {
    let rules = parsed_rules(
        "Probe Commander Attack Watch",
        "Artifact",
        "Whenever your commander attacks, you gain 1 life.",
    );
    assert_eq!(rules[0]["event"]["ownership"], json!("owned"));
    let pattern = super::super::event_model::combat_event_pattern(&rules[0]["event"])
        .expect("a combat pattern")
        .expect("a supported combat pattern");
    assert_eq!(pattern.ownership, Some(true));
}

/// Parser/runtime contract (CR 113.6): the event kinds the parser admits by
/// kind alone for a card-zone observer are the kinds the runtime publishes
/// to card-zone observers, except the kinds the runtime reads through a
/// typed pattern, each proven here with the parser's shape; for a kind of
/// the shared list neither side admits an event naming the observer's own
/// permanent.
#[test]
fn parser_and_runtime_card_zone_event_kinds_agree() {
    use super::super::zone_of_function::CARD_ZONE_OBSERVED_EVENT_KINDS;
    let parser = deepdeck_oracle::oracle::card_zone_observed_event_kinds();
    // Read by the runtime's entry publication (`zone_change_pattern`), not
    // its kind list: the shape the parser lowers `a creature enters` to.
    let typed = [(
        "permanentEntered",
        json!({
            "kind": "permanentEntered",
            "anyController": true,
            "where": {"kind": "cardTypeContains", "value": "Creature"},
        }),
    )];
    for kind in CARD_ZONE_OBSERVED_EVENT_KINDS {
        assert!(parser.contains(&kind), "runtime-only card-zone kind {kind}");
    }
    for kind in parser {
        if let Some((_, event)) = typed.iter().find(|(typed_kind, _)| typed_kind == kind) {
            // The parser's entry shape names no object: the entering
            // permanent is the filtered one, never the observer.
            assert!(card_zone_event_observed(event), "{event}");
            continue;
        }
        assert!(
            CARD_ZONE_OBSERVED_EVENT_KINDS.contains(kind),
            "parser-only card-zone kind {kind}"
        );
        let event = json!({ "kind": kind });
        assert!(card_zone_event_observed(&event), "{event}");
        let mut own = event.clone();
        own["object"] = json!({"kind": "self"});
        assert!(!card_zone_event_observed(&own), "{own}");
    }
}
