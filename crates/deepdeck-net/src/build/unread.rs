//! Port of `petri_unread.py` (54 live lines): what of a card the playable net does not do, and does not say.
//!
//! `text_gaps` and `unmapped` are cheap and are on every net (`PetriNet.unread`). The exact answers (`unread_effects`, a net
//! per effect) are made and stored outside: this crate reads no file and no environment, so `answers` is given what was
//! stored and the mark of the code that made it (Python: `DEEPDECK_NET_UNREAD` and a hash of its own sources).

use super::targets::becomes;
use super::tools::{text_of, text_or};
use crate::cards::card_rest::paragraphs;
use crate::cards::readers::{animation_colors, effect_paths};
use crate::{Ir, Map, Sym, sym};
use sha2::{Digest, Sha256};

/// `card.get("definition") or card`.
fn definition_of(card: &Ir) -> &Ir {
    card.get("definition").or(card)
}

/// `text` for each card with more paragraphs than compiled rules (its text must be on it; without one, nothing is known and
/// nothing is said).
pub fn text_gaps(cards: &[Ir]) -> Map<Sym, Vec<Sym>> {
    cards
        .iter()
        .map(definition_of)
        .filter(|definition| {
            let (texts, rules) = paragraphs(definition);
            texts > rules
        })
        .map(|definition| (text_of(definition.get("name")), vec!["text".into()]))
        .collect()
}

/// Per card, each part the effect graph has no reading for, `kind@path`: the net is built from that graph.
pub fn unmapped(graph: &Ir) -> Map<Sym, Vec<Sym>> {
    let mut found: Map<Sym, Vec<Sym>> = Map::default();
    for part in graph.get("unmapped").items() {
        let said = sym!(
            "{}@{}",
            text_of(part.get("kind")),
            text_or(part.get("path"))
        );
        let held = found.entry(text_of(part.get("card"))).or_default();
        if !held.contains(&said) {
            held.push(said);
        }
    }
    found
}

/// Per card, each effect that changes a colour and that no kind of the net reads, `kind@path`: a creature keeps there the
/// colour of its card. The effect graph calls these effects neutral (`walker`), so `unmapped` never told them. Two forms are
/// read: beside a "loses all abilities" (`becomes`), and a permanent that makes itself a creature (`animation_colors`).
pub fn color_changes(cards: &[Ir]) -> Map<Sym, Vec<Sym>> {
    const CHANGES: [&str; 5] = [
        "setColors",
        "addColors",
        "setColor",
        "setAllColors",
        "setStoredColor",
    ];
    let list = |path: &str| path.rsplit_once('[').map(|(head, _)| head.to_string());
    let mut found: Map<Sym, Vec<Sym>> = Map::default();
    for definition in cards.iter().map(definition_of) {
        let effects = effect_paths(definition.get("rules"), "rules".into());
        let awake = animation_colors(definition).map(|(path, _)| path);
        for (path, effect) in &effects {
            let read = awake == Some(*path)
                || effects.iter().any(|(p, e)| {
                    e.kind() == "installLoseAllAbilities"
                        && list(p.as_str()) == list(path.as_str())
                        && e.get("object") == effect.get("object")
                        && becomes(definition, *p).is_some_and(|(colors, ..)| colors.is_some())
                });
            if !CHANGES.contains(&effect.kind()) || read {
                continue;
            }
            let said = sym!("{}@{path}", effect.kind());
            let held = found.entry(text_of(definition.get("name"))).or_default();
            if !held.contains(&said) {
                held.push(said);
            }
        }
    }
    found
}

/// What the answer for a card depends on: its rules, what it is, and the net's code.
pub fn answer_key(card: &Ir, code: &str) -> Sym {
    let held = Ir::list(
        [
            "name",
            "typeLine",
            "manaCost",
            "power",
            "toughness",
            "rules",
        ]
        .map(|k| card.get(k).clone()),
    )
    .json(true);
    let hash = Sha256::digest(format!("{code}:{held}").as_bytes());
    hash[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        .into()
}

/// The stored answers, by `answer_key`, from the text of their file.
pub fn stored(text: &str) -> Result<Map<Sym, Vec<Sym>>, serde_json::Error> {
    let held = Ir::parse(text)?;
    Ok(held
        .entries()
        .iter()
        .map(|(key, parts)| (*key, parts.items().iter().map(text_of).collect()))
        .collect())
}

/// The stored losses of each card, `kind@path`, and the cards with no answer made by this code (`held`: None with no file).
pub fn answers(
    cards: &[Ir],
    held: Option<(&Map<Sym, Vec<Sym>>, &str)>,
) -> (Map<Sym, Vec<Sym>>, Vec<Sym>) {
    let mut found: Map<Sym, Vec<Sym>> = Map::default();
    let mut unknown: Vec<Sym> = Vec::new();
    for definition in cards.iter().map(definition_of) {
        let name = text_of(definition.get("name"));
        match held.and_then(|(held, code)| held.get(&answer_key(definition, code))) {
            None => unknown.push(name),
            Some(parts) if !parts.is_empty() => {
                found.insert(name, parts.clone());
            }
            Some(_) => {}
        }
    }
    unknown.sort_unstable();
    unknown.dedup();
    (found, unknown)
}

// Not used by v5, not ported: _card, _spell, _asked, store_answers, _spots, _moves, _built, _names, _read_by_its_choice, unread_effects
