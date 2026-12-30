//! Port of `card_rest.py` (16 live lines): the one reading the net asks of it.

use crate::Ir;
use regex::Regex;
use std::sync::LazyLock;

static REMINDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^()]*\)").expect("a pattern"));

/// Whether a later paragraph is compiled within the ability of the first (CR 113.3a): what is done "instead" on a condition,
/// or a delayed trigger ("at the beginning of your next upkeep, pay {2}{B}").
fn in_the_spell(card: &Ir, line: &str) -> bool {
    let spells = card.get("rules").items().iter();
    spells.filter(|r| r.kind() == "spellAbility").any(|spell| {
        spell.get("effects").items().iter().any(|e| {
            matches!(e.kind(), "conditional" | "conditionalEffect")
                && e.get("then").truthy()
                && e.get("else").truthy()
                && line.contains("instead")
                || e.kind() == "installDelayedStepTrigger"
                    && line.starts_with("At the beginning of your next ")
        })
    })
}

/// How many paragraphs of rules the card has, and how many rules were compiled, with all its faces.
pub fn paragraphs(card: &Ir) -> (i64, i64) {
    let texts: Vec<&Ir> = if card.get("oracleText").truthy() {
        vec![card.get("oracleText")]
    } else {
        card.get("faces")
            .items()
            .iter()
            .map(|f| f.get("oracleText"))
            .collect()
    };
    let mut lines = 0;
    for text in texts.into_iter().filter(|t| t.truthy()) {
        let whole = text.py_str();
        let bare = REMINDER.replace_all(&whole, "");
        let own = bare
            .split('\n')
            .map(str::trim_start)
            .filter(|l| !l.is_empty() && !l.starts_with('•') && !l.starts_with("+ "));
        let first = own.clone().take(1);
        lines += first
            .chain(own.skip(1).filter(|line| !in_the_spell(card, line)))
            .count() as i64;
    }
    fn rules(body: &Ir) -> i64 {
        body.items()
            .iter()
            .map(|rule| {
                let (faces, spell) = (rule.get("splitFaces"), rule.get("spell"));
                if faces.truthy() {
                    faces
                        .items()
                        .iter()
                        .map(|half| rules(half.get("rules")))
                        .sum()
                } else if spell.is_map() && spell.get("rules").truthy() {
                    rules(spell.get("rules"))
                } else {
                    i64::from(rule.kind() != "rulesMarker")
                }
            })
            .sum()
    }
    (lines, rules(card.get("rules")))
}

// Not used by v5, not ported: effect_nodes, _paid_by_another, _walk, mana_colors, _strings, _Where, _count, rest, _audit, _moves, _named, _lifelink, _arriving_counters, _events, _effect
