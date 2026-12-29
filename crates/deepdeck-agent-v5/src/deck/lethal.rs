//! Port of `lethal.py`: the keywords of a card.

use deepdeck_net::{Ir, Set, Sym};

fn text(value: Option<&Ir>, missing: &str) -> Sym {
    value.map_or(Sym::new(missing), |v| v.py_str().into())
}

/// Keyword kinds of a card or token: `keywordAbility` and `keywordAbilityGroup`.
pub fn keywords_of(rules: &[Ir]) -> Set<Sym> {
    let mut out: Set<Sym> = Set::default();
    for rule in rules {
        match rule.kind() {
            "keywordAbility" => {
                out.insert(text(rule.get("ability").find("kind"), ""));
            }
            "keywordAbilityGroup" => {
                out.extend(
                    rule.get("abilities")
                        .items()
                        .iter()
                        .filter(|a| a.is_map())
                        .map(|a| text(a.find("kind"), "None")),
                );
            }
            kind @ ("flying" | "trample" | "haste" | "menace" | "reach" | "indestructible"
            | "hexproof") => {
                out.insert(kind.into());
            }
            _ => {}
        }
    }
    out
}

// Not used by v5, not ported: everything else (the lethal clock of the matchup report).
