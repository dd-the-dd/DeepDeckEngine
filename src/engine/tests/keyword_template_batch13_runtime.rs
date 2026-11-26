//! Batch 13 keyword rows and cast records, run from real Oracle text through
//! the playable-card adapter: the kick record of a kicked spell (CR
//! 702.33d-f: multikicker repetitions, two kicker costs, `kicked with its
//! {R} kicker`), the repeated additional cost of squad (CR 702.157a), the
//! keyword abilities a permanent enters with (CR 614.1c) and firebending's
//! mana retained until end of combat (CR 702.189a).
use super::*;

fn compiled(
    name: &str,
    type_line: &str,
    power_toughness: Option<(&str, &str)>,
    mana_cost: &str,
    oracle: &str,
) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace([' ', ',', '\''], "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: power_toughness.map(|(power, _)| power.to_string()),
        toughness: power_toughness.map(|(_, toughness)| toughness.to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

/// The flags the permanent keeps from one casting declaration: the same
/// follow-ups the resolving permanent spell records.
fn cast_record(decisions: &BTreeMap<String, Value>) -> BTreeMap<String, bool> {
    super::super::casting_cost::CastingMode::of(decisions)
        .follow_up_flags()
        .map(|flag| (flag, true))
        .collect()
}

fn decisions(entries: &[(&str, Value)]) -> BTreeMap<String, Value> {
    entries
        .iter()
        .map(|(id, value)| ((*id).to_string(), value.clone()))
        .collect()
}

const EVERFLOWING_CHALICE: &str = "Multikicker {2} (You may pay an additional {2} any number of times as you cast this spell.)\nThis artifact enters with a charge counter on it for each time it was kicked.\n{T}: Add {C} for each charge counter on this artifact.";

/// CR 702.33c, 702.33e: a multikicker is declared any number of times the
/// caster can pay, each repetition adds the cost to the total, and the
/// permanent enters with one charge counter per repetition.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn a_chalice_kicked_three_times_pays_three_kicker_costs_and_enters_with_three_counters() {
    let chalice = compiled(
        "Everflowing Chalice",
        "Artifact",
        None,
        "{0}",
        EVERFLOWING_CHALICE,
    );
    let mut engine = test_engine(2);
    engine.state.players[0].mana_pool = floating_mana(&["C", "C", "C", "C", "C", "C"]);
    let declarations = engine
        .declarations_for_card(&chalice, "player-0")
        .expect("the multikicker declarations");
    let counts = declarations
        .iter()
        .filter_map(|declaration| declaration.decisions.get("kickCount"))
        .filter_map(Value::as_u64)
        .collect::<BTreeSet<_>>();
    // Six mana pays {2} at most three times; zero declines the kicker.
    assert_eq!(counts, BTreeSet::from([0, 1, 2, 3]));
    let thrice = declarations
        .iter()
        .find(|declaration| declaration.decisions.get("kickCount") == Some(&json!(3)))
        .expect("kicked three times");
    assert_eq!(
        engine.casting_additional_mana_costs(&chalice, "player-0", &thrice.decisions),
        vec!["{2}".to_string(), "{2}".to_string(), "{2}".to_string()]
    );

    let mut entering = test_instance("everflowing-chalice", chalice.clone(), "player-0");
    entering.flags.extend(cast_record(&thrice.decisions));
    assert_eq!(entering.flags.get("kicked"), Some(&true));
    engine
        .apply_enter_replacements(&mut entering, &mut EmeritusDecisionProvider)
        .expect("the chalice enters");
    assert_eq!(entering.counters.get("charge"), Some(&3));

    // Not kicked: no counter (the record is zero, not unknown).
    let mut unkicked = test_instance("unkicked-chalice", chalice, "player-0");
    unkicked
        .flags
        .extend(cast_record(&decisions(&[("kickCount", json!(0))])));
    assert!(unkicked.flags.is_empty());
    engine
        .apply_enter_replacements(&mut unkicked, &mut EmeritusDecisionProvider)
        .expect("the unkicked chalice enters");
    assert_eq!(unkicked.counters.get("charge").copied().unwrap_or(0), 0);
}

/// CR 702.33f: each paid kicker cost is recorded by its printed cost, and
/// `kicked with its {R} kicker` reads only that one.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn a_battlemage_triggers_only_the_abilities_of_its_paid_kicker_costs() {
    let battlemage = compiled(
        "Thornscape Battlemage",
        "Creature \u{2014} Elf Wizard",
        Some(("2", "2")),
        "{2}{G}",
        "Kicker {R} and/or {W} (You may pay an additional {R} and/or {W} as you cast this spell.)\nWhen this creature enters, if it was kicked with its {R} kicker, it deals 2 damage to any target.\nWhen this creature enters, if it was kicked with its {W} kicker, destroy target artifact.",
    );
    let kicker = battlemage
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("keywordAbility"))
        .expect("the kicker ability");
    assert_eq!(
        kicker["ability"]["costs"],
        json!([
            { "kind": "payMana", "manaCost": "{R}" },
            { "kind": "payMana", "manaCost": "{W}" },
        ])
    );
    let red_only = decisions(&[
        ("kickerPaid:{R}", json!(true)),
        ("kickerPaid:{W}", json!(false)),
    ]);
    let mut engine = test_engine(2);
    let mut entering = test_instance("battlemage", battlemage, "player-0");
    entering.flags.extend(cast_record(&red_only));
    assert_eq!(entering.flags.get("kickerPaid:{R}"), Some(&true));
    assert!(!entering.flags.contains_key("kickerPaid:{W}"));
    assert_eq!(entering.flags.get("kickCount:1"), Some(&true));
    assert!(!entering.flags.contains_key("kickCount:2"));
    engine.state.players[0].battlefield.push(entering.clone());
    // A legal target for the {W} ability, so only its condition can keep it
    // off the stack.
    engine.state.players[1].battlefield.push(test_instance(
        "opposing-relic",
        test_definition("opposing-relic", "Artifact"),
        "player-1",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.enqueue_enter_battlefield_triggers(&entering);
    assert_eq!(
        engine.state.stack.len(),
        1,
        "only the {{R}} kicker's ability triggers"
    );
}

/// CR 702.157a: squad paid twice puts its cost into the total twice and
/// the entry trigger creates two token copies; unpaid, nothing triggers.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn squad_paid_twice_creates_two_token_copies() {
    let guard = compiled(
        "Ultramarines Honour Guard",
        "Creature \u{2014} Astartes Warrior",
        Some(("2", "2")),
        "{3}{W}",
        "Squad {2} (As an additional cost to cast this spell, you may pay {2} any number of times. When this creature enters, create that many tokens that are copies of it.)\nOther creatures you control get +1/+1.",
    );
    let mut engine = test_engine(2);
    engine.state.players[0].mana_pool = floating_mana(&["C", "C", "C", "C", "C", "C", "C", "W"]);
    let declarations = engine
        .declarations_for_card(&guard, "player-0")
        .expect("the squad declarations");
    let twice = declarations
        .iter()
        .find(|declaration| {
            declaration.decisions.get("additionalCostRepetitions") == Some(&json!(2))
        })
        .expect("squad paid twice");
    assert_eq!(
        engine.casting_additional_mana_costs(&guard, "player-0", &twice.decisions),
        vec!["{2}".to_string(), "{2}".to_string()]
    );

    let mut entering = test_instance("honour-guard", guard.clone(), "player-0");
    entering.flags.extend(cast_record(&twice.decisions));
    engine.state.players[0].battlefield.push(entering.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.enqueue_enter_battlefield_triggers(&entering);
    assert_eq!(engine.state.stack.len(), 1, "the squad trigger");
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the squad trigger resolves");
    let copies = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| {
            permanent.definition.is_token
                && permanent.definition.name == "Ultramarines Honour Guard"
        })
        .count();
    assert_eq!(copies, 2);

    // Unpaid: the intervening `if` keeps the trigger off the stack.
    let mut engine = test_engine(2);
    let unpaid = test_instance("unpaid-guard", guard, "player-0");
    engine.state.players[0].battlefield.push(unpaid.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.enqueue_enter_battlefield_triggers(&unpaid);
    assert!(engine.state.stack.is_empty());
}

/// CR 614.1c: a kicked Kavu Titan enters with its counters and trample;
/// unkicked it enters with neither.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn a_kicked_creature_enters_with_its_counters_and_its_keyword() {
    let titan = compiled(
        "Kavu Titan",
        "Creature \u{2014} Kavu",
        Some(("2", "2")),
        "{1}{G}",
        "Kicker {2}{G} (You may pay an additional {2}{G} as you cast this spell.)\nIf this creature was kicked, it enters with three +1/+1 counters on it and with trample.",
    );
    let mut engine = test_engine(2);
    let has_trample = |card: &CardInstance| {
        card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility") && rule["ability"]["kind"] == "trample"
        })
    };
    let mut kicked = test_instance("kicked-titan", titan.clone(), "player-0");
    kicked
        .flags
        .extend(cast_record(&decisions(&[("kicked", json!(true))])));
    engine
        .apply_enter_replacements(&mut kicked, &mut EmeritusDecisionProvider)
        .expect("the kicked titan enters");
    assert_eq!(kicked.counters.get("+1/+1"), Some(&3));
    assert!(has_trample(&kicked));

    let mut unkicked = test_instance("unkicked-titan", titan, "player-0");
    engine
        .apply_enter_replacements(&mut unkicked, &mut EmeritusDecisionProvider)
        .expect("the unkicked titan enters");
    assert_eq!(unkicked.counters.get("+1/+1").copied().unwrap_or(0), 0);
    assert!(!has_trample(&unkicked));
}

/// CR 702.189a: firebending mana survives the step ends inside the combat
/// phase and empties when combat ends; ordinary mana empties at once.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn firebending_mana_lasts_until_the_combat_phase_ends() {
    let azula = compiled(
        "Fire Lord Azula",
        "Legendary Creature \u{2014} Human Noble",
        Some(("4", "4")),
        "{1}{U}{B}{R}",
        "Firebending 2 (Whenever this creature attacks, add {R}{R}. This mana lasts until end of combat.)",
    );
    assert!(
        serde_json::to_string(&azula.rules)
            .expect("rules serialize")
            .contains("retainedUntilEndOfCombat")
    );
    let mut engine = test_engine(2);
    let retained = FloatingMana {
        symbol: "R".to_string(),
        spend_restriction: Some(json!({ "retainedUntilEndOfCombat": true })),
    };
    engine.state.players[0].mana_pool = vec![
        retained.clone(),
        FloatingMana {
            symbol: "G".to_string(),
            spend_restriction: None,
        },
    ];
    engine.state.step = GameStep::DeclareAttackers;
    engine.empty_mana_pools_as_step_ends(&GameStep::DeclareBlockers);
    assert_eq!(engine.state.players[0].mana_pool, vec![retained]);
    engine.state.step = GameStep::CombatDamage;
    engine.empty_mana_pools_as_step_ends(&GameStep::PostcombatMain);
    assert!(engine.state.players[0].mana_pool.is_empty());
}

/// CR 702.23a: rampage counts the blockers beyond the first with the shared
/// arithmetic and greatest-of quantity (never below zero).
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn rampage_scales_its_bonus_by_the_blockers_beyond_the_first() {
    let giant = compiled(
        "Craw Giant",
        "Creature \u{2014} Giant",
        Some(("6", "4")),
        "{3}{G}{G}{G}{G}",
        "Trample\nRampage 2 (Whenever this creature becomes blocked, it gets +2/+2 until end of turn for each creature blocking it beyond the first.)",
    );
    let rampage = serde_json::to_string(&giant.rules).expect("rules serialize");
    assert!(rampage.contains("\"maximum\""), "{rampage}");
    assert!(rampage.contains("\"subtract\""), "{rampage}");
}

/// CR 702.33d: `Whenever you cast a kicked spell` reads the cast spell's own
/// kick record; the filter is admitted only for cast events.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn a_cast_trigger_reads_the_kick_record_of_the_cast_spell() {
    use super::super::cast_events::{CastEventRecord, cast_spell_filter_supported};
    let engine = test_engine(2);
    let spell = test_definition("burst", "Instant");
    let targets = BTreeMap::new();
    let filter = json!({
        "kind": "and",
        "operands": [
            { "kind": "hasDesignation", "designation": "kicked" },
            { "kind": "cardTypeContains", "value": "Instant" },
        ],
    });
    assert!(cast_spell_filter_supported(&filter));
    assert!(!cast_spell_filter_supported(
        &json!({ "kind": "hasDesignation", "designation": "renowned" })
    ));
    let matches = |cast: &BTreeMap<String, Value>| {
        engine.cast_spell_matches(
            &filter,
            &CastEventRecord {
                caster: "player-0",
                owner: Some("player-0"),
                spell: &spell,
                decisions: cast,
                targets: &targets,
            },
        )
    };
    assert!(matches(&decisions(&[("kicked", json!(true))])));
    assert!(matches(&decisions(&[("kickCount", json!(2))])));
    assert!(matches(&decisions(&[("kickerPaid:{R}", json!(true))])));
    assert!(!matches(&decisions(&[("kicked", json!(false))])));
    assert!(!matches(&BTreeMap::new()));
}

/// CR 702.33f, 614.1c: each kicker cost of a Volver decides its own entry;
/// the {W} kicker adds a counter and a quoted ability, the {1}{G} kicker two
/// counters and trample.
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-2"))]
#[test]
fn each_paid_kicker_cost_of_a_volver_adds_its_own_entering_state() {
    let volver = compiled(
        "Necravolver",
        "Creature \u{2014} Volver",
        Some(("2", "2")),
        "{2}{B}",
        "Kicker {1}{G} and/or {W} (You may pay an additional {1}{G} and/or {W} as you cast this spell.)\nIf this creature was kicked with its {1}{G} kicker, it enters with two +1/+1 counters on it and with trample.\nIf this creature was kicked with its {W} kicker, it enters with a +1/+1 counter on it and with \"Whenever this creature deals damage, you gain that much life.\"",
    );
    let mut engine = test_engine(2);
    let triggered = |card: &CardInstance| {
        card.definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("triggeredAbility"))
            .count()
    };
    let has_trample = |card: &CardInstance| {
        card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility") && rule["ability"]["kind"] == "trample"
        })
    };
    let printed_triggers = triggered(&test_instance("printed", volver.clone(), "player-0"));

    let mut white = test_instance("white-volver", volver.clone(), "player-0");
    white.flags.extend(cast_record(&decisions(&[
        ("kickerPaid:{1}{G}", json!(false)),
        ("kickerPaid:{W}", json!(true)),
    ])));
    engine
        .apply_enter_replacements(&mut white, &mut EmeritusDecisionProvider)
        .expect("the white-kicked volver enters");
    assert_eq!(white.counters.get("+1/+1"), Some(&1));
    assert_eq!(triggered(&white), printed_triggers + 1);
    assert!(!has_trample(&white));

    let mut both = test_instance("both-volver", volver, "player-0");
    both.flags.extend(cast_record(&decisions(&[
        ("kickerPaid:{1}{G}", json!(true)),
        ("kickerPaid:{W}", json!(true)),
    ])));
    engine
        .apply_enter_replacements(&mut both, &mut EmeritusDecisionProvider)
        .expect("the fully kicked volver enters");
    assert_eq!(both.counters.get("+1/+1"), Some(&3));
    assert!(has_trample(&both));
    assert_eq!(triggered(&both), printed_triggers + 1);
}
