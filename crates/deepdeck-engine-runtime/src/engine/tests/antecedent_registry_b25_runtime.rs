//! Runtime proofs of the batch 25 antecedent registry producers:
//!
//! - the permanent a closed conditional branch put onto the battlefield is
//!   the antecedent of a later `that NOUN` its branch condition proves
//!   (`If it's a creature card, put it onto the battlefield. That creature
//!   gains haste`, CR 608.2c); when the branch is not taken nothing is
//!   bound and the later instruction affects no object;
//! - every real card of the lane compiles to executable rules.
//!
//! The parser side is pinned by the parser fixture
//! `antecedent-registry-kind-dispatch-batch25.json`. Helpers are local so
//! the module also runs on its own.
use super::*;

const KILLER_INSTINCT: &str = "At the beginning of your upkeep, reveal the top card of your library. If it's a creature card, put it onto the battlefield. That creature gains haste until end of turn. Sacrifice it at the beginning of the next end step.";

fn canonical_rules(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{name}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .collect()
}

/// Resolves the upkeep trigger of a Killer Instinct-shaped source whose
/// controller's library holds exactly `top`.
fn resolve_upkeep_reveal(top: CardInstance) -> GameEngine {
    let rule = canonical_rules("Killer Instinct", "Enchantment", KILLER_INSTINCT).remove(0);
    assert!(rule_is_executable(&rule), "{rule:#}");
    let mut engine = test_engine(2);
    let source = test_instance(
        "instinct",
        test_definition("instinct", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].library.clear();
    engine.state.players[0].library.push(top);
    let stack = StackObject {
        id: "stack:instinct".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(rule["kind"].as_str().unwrap_or_default().to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the trigger resolves");
    engine
}

fn battlefield_card(engine: &GameEngine, id: &str) -> Option<CardInstance> {
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == id)
        .cloned()
}

/// The revealed creature card enters, and the creature the branch put onto
/// the battlefield is the one `That creature` grants haste to.
#[test]
fn a_branch_moved_creature_is_the_antecedent_of_the_next_sentence() {
    let engine = resolve_upkeep_reveal(test_instance(
        "revealed-bear",
        test_definition("revealed-bear", "Creature \u{2014} Bear"),
        "player-0",
    ));
    let bear = battlefield_card(&engine, "revealed-bear").expect("the creature card entered");
    assert!(engine.permanent_has_keyword(&bear, "haste"));
}

/// A revealed noncreature card stays in the library: the branch was not
/// taken, so `That creature` names no object and no permanent of the
/// controller (the source included) gains haste.
#[test]
fn an_untaken_branch_binds_no_object_for_the_next_sentence() {
    let engine = resolve_upkeep_reveal(test_instance(
        "revealed-land",
        test_definition("revealed-land", "Land"),
        "player-0",
    ));
    assert!(battlefield_card(&engine, "revealed-land").is_none());
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "revealed-land"),
        "the noncreature card stays on top of the library"
    );
    for permanent in &engine.state.players[0].battlefield {
        assert!(
            !engine.permanent_has_keyword(permanent, "haste"),
            "{} gained no haste",
            permanent.instance_id
        );
    }
}

/// Every real card of the lane compiles to rules the runtime executes.
#[test]
fn the_antecedent_registry_cards_compile_to_executable_rules() {
    let cards = [
        ("Killer Instinct", "Enchantment", KILLER_INSTINCT),
        (
            "Impromptu Raid",
            "Enchantment",
            "{2}{R/G}: Reveal the top card of your library. If it isn't a creature card, put it into your graveyard. Otherwise, put that card onto the battlefield. That creature gains haste. Sacrifice it at the beginning of the next end step.",
        ),
        (
            "There Is No Refuge",
            "Scheme",
            "When you set this scheme in motion, it deals 3 damage to up to one target creature. Create a 3/3 black Horror creature token.",
        ),
        (
            "Zhur-Taa Druid",
            "Creature \u{2014} Human Druid",
            "{T}: Add {G}.\nWhenever you tap this creature for mana, it deals 1 damage to each opponent.",
        ),
    ];
    for (name, type_line, oracle_text) in cards {
        for rule in canonical_rules(name, type_line, oracle_text) {
            assert!(rule_is_executable(&rule), "{name}: {rule:#}");
        }
    }
}
