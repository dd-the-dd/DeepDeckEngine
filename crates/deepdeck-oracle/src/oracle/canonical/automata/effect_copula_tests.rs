//! The copula in effect position (`That creature is ...`, `It's ...`,
//! `They're ...`): the shared characteristic-change complement of
//! `becomes`, with coordinated copulas and `has no abilities`. Real cards,
//! a sibling written with other characteristics, and near misses.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};
use serde_json::{Value, json};

fn parse(name: &str, type_line: &str, text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}{B}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn canonical_rules(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse(name, type_line, text);
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    Value::Array(
        parsed
            .abilities
            .iter()
            .map(|ability| ability.rule.clone().expect("canonical rule"))
            .collect(),
    )
}

/// The first object of `value` (at any depth) whose `kind` is `kind`.
fn find_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if map.get("kind") == Some(&json!(kind)) {
                return Some(value);
            }
            map.values().find_map(|child| find_kind(child, kind))
        }
        Value::Array(items) => items.iter().find_map(|child| find_kind(child, kind)),
        _ => None,
    }
}

#[test]
fn contracted_copula_states_power_toughness_and_types() {
    // Cyber Conversion: `It's a 2/2 Cyberman artifact creature.` (CR 205.1,
    // 613.4b) names the stated base power and toughness of the anaphor.
    let rules = canonical_rules(
        "Cyber Conversion",
        "Instant",
        "Turn target creature face down. It's a 2/2 Cyberman artifact creature.",
    );
    let stats = find_kind(&rules, "setBasePowerToughness").expect("base stats");
    assert!(
        !stats["power"].is_null() && !stats["toughness"].is_null(),
        "{rules:#}"
    );
    assert!(find_kind(&rules, "modifySubtypeSet").is_some(), "{rules:#}");
}

#[test]
fn coordinated_copulas_share_the_subject() {
    // Chainer, Dementia Master: `is black and is a Nightmare in addition to
    // its other creature types` (CR 105.3, 205.1b).
    let rules = canonical_rules(
        "Chainer, Dementia Master",
        "Legendary Creature — Human Minion",
        "{B}{B}{B}, Pay 3 life: Put target creature card from a graveyard onto the battlefield under your control. That creature is black and is a Nightmare in addition to its other creature types.",
    );
    let colors = find_kind(&rules, "setColors").expect("colors");
    assert_eq!(colors["colors"], json!(["B"]), "{rules:#}");
    let subtypes = find_kind(&rules, "modifySubtypeSet").expect("subtypes");
    assert_eq!(subtypes["mode"], "add", "{rules:#}");
    assert_eq!(subtypes["subtypes"], json!(["Nightmare"]), "{rules:#}");
}

#[test]
fn copula_coordinates_a_loss_of_every_ability() {
    // Xu-Ifit, Osteoharmonist: `It's a Skeleton in addition to its other
    // types and has no abilities.` (CR 613.1f).
    let rules = canonical_rules(
        "Xu-Ifit, Osteoharmonist",
        "Legendary Creature — Human Wizard",
        "{T}: Return target creature card from your graveyard to the battlefield. It's a Skeleton in addition to its other types and has no abilities. Activate only as a sorcery.",
    );
    assert!(
        find_kind(&rules, "loseAllAbilitiesPermanently").is_some(),
        "{rules:#}"
    );
}

#[test]
fn copula_reads_a_color_and_base_stats_with_types() {
    // Sibling: a color, types and `with base power and toughness` stated by
    // the copula of the moved permanent.
    let rules = canonical_rules(
        "Copula Probe",
        "Sorcery",
        "Return target creature card from your graveyard to the battlefield. It's a green Mutant with base power and toughness 3/3.",
    );
    assert_eq!(
        find_kind(&rules, "setColors").expect("colors")["colors"],
        json!(["G"]),
        "{rules:#}"
    );
    assert!(
        find_kind(&rules, "setBasePowerToughness").is_some(),
        "{rules:#}"
    );
}

#[test]
fn retained_colors_are_refused_by_the_lowering() {
    // Near miss: `in addition to its other colors` adds colors (CR 105.3);
    // the runtime only sets them, so the change is refused, never set.
    let parsed = parse(
        "Rise from the Grave",
        "Sorcery",
        "Put target creature card from a graveyard onto the battlefield under your control. That creature is a black Zombie in addition to its other colors and types.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    assert!(
        format!("{:?}", parsed.diagnostics).contains("additive color"),
        "{:#?}",
        parsed.diagnostics
    );
}

#[test]
fn copula_with_a_supertype_alone_is_refused() {
    // Near miss: a supertype has no resolved characteristic primitive.
    let parsed = parse(
        "Supertype Probe",
        "Sorcery",
        "Return target creature card from your graveyard to the battlefield. It's legendary.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
}
