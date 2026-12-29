//! Port of `own_subtypes.py`: the subtypes a card gives itself in its rules text.

use crate::{Ir, Sym, ir, sym};

pub fn own_subtypes(rules: &Ir) -> Vec<Sym> {
    let itself = ir!({"kind": "self"});
    let in_play =
        ir!({"kind": "inZone", "object": itself.clone(), "zone": ir!({"kind": "battlefield"})});
    let mut out = Vec::new();
    for rule in rules.items() {
        let while_ = rule.get("activeWhile");
        if rule.kind() != "staticAbility" || !(while_.is_null() || *while_ == in_play) {
            continue;
        }
        for change in rule.get("modifiers").items() {
            if change.kind() == "addSubtype"
                && change.get("subtype").truthy()
                && *change.get("objects") == itself
            {
                out.push(change.get("subtype").py_str().into());
            }
        }
    }
    out
}

pub fn with_own_subtypes(definition: &Ir) -> Ir {
    let held = definition.get("typeLine");
    let line = if held.truthy() {
        held.py_str()
    } else {
        String::new()
    };
    let (head, tail) = line.split_once('—').unwrap_or((&line, ""));
    let mut printed: Vec<Sym> = tail.split_whitespace().map(Sym::from).collect();
    let more: Vec<Sym> = own_subtypes(definition.get("rules"))
        .into_iter()
        .filter(|s| !printed.contains(s))
        .collect();
    if more.is_empty() {
        return definition.clone();
    }
    printed.extend(more);
    let types: Vec<&str> = printed.iter().map(|s| s.as_str()).collect();
    definition.with("typeLine", sym!("{} — {}", head.trim(), types.join(" ")))
}
