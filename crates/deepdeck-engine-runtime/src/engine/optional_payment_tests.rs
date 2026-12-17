use serde_json::json;

use super::{mana_cost_supported, resolve_mana_cost};

#[test]
fn fixed_dynamic_and_combined_mana_cost_representations() {
    let fixed = json!({ "kind": "payMana", "manaCost": "{2}" });
    let dynamic = json!({
        "kind": "payMana",
        "genericAmount": { "kind": "powerOf", "object": { "kind": "self" } },
    });
    // `pay {X}{R}`: the chosen generic amount plus the fixed symbols.
    let combined = json!({
        "kind": "payMana",
        "manaCost": "{R}",
        "genericAmount": { "kind": "integer", "value": 2 },
    });
    let empty = json!({ "kind": "payMana" });

    assert!(mana_cost_supported(&fixed, |_| true, |_| false));
    assert!(mana_cost_supported(&dynamic, |_| false, |_| true));
    assert!(mana_cost_supported(&combined, |_| true, |_| true));
    assert!(!mana_cost_supported(&combined, |_| false, |_| true));
    assert!(!mana_cost_supported(&empty, |_| true, |_| true));
    assert_eq!(
        resolve_mana_cost(&combined, |_| Some(3)).as_deref(),
        Some("{3}{R}")
    );
}

#[test]
fn dynamic_generic_amount_materializes_and_clamps_at_zero() {
    let cost = json!({
        "kind": "payMana",
        "genericAmount": { "kind": "powerOf", "object": { "kind": "self" } },
    });

    assert_eq!(
        resolve_mana_cost(&cost, |_| Some(3)).as_deref(),
        Some("{3}")
    );
    assert_eq!(
        resolve_mana_cost(&cost, |_| Some(-2)).as_deref(),
        Some("{0}")
    );
}
