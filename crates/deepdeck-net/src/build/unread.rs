//! Port of `petri_unread.py` (54 live lines): what of a card the playable net does not do, and does not say.
//!
//! `text_gaps` and `unmapped` are cheap and are on every net (`PetriNet.unread`). The exact answers (`unread_effects`, a net
//! per effect) are made and stored outside: this crate reads no file and no environment, so `answers` is given what was
//! stored and the mark of the code that made it (Python: `DEEPDECK_NET_UNREAD` and a hash of its own sources).

use super::targets::becomes;
use super::tools::{text_of, text_or};
use crate::cards::card_rest::paragraphs;
use crate::cards::readers::{animation_colors, effect_paths, target_colors};
use crate::{Ir, Map, Sym, ir, sym};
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
/// colour of its card. The effect graph calls these effects neutral (`walker`), so `unmapped` never told them. Three forms are
/// read: beside a "loses all abilities" (`becomes`), a permanent that makes itself a creature (`animation_colors`), and a
/// target creature until end of turn (`target_colors`). The creature types a target gets are told too: no kind holds them.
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
            let typed = effect.kind() == "modifySubtypeSet"
                && effect.get("object").kind() == "chosenTarget"
                && effect.get("subtypeClass").text() != "land"; // (a land's: `unmapped`)
            let read = awake == Some(*path)
                || target_colors(definition, *path).is_some()
                || effects.iter().any(|(p, e)| {
                    e.kind() == "installLoseAllAbilities"
                        && list(p.as_str()) == list(path.as_str())
                        && e.get("object") == effect.get("object")
                        && becomes(definition, *p).is_some_and(|(colors, ..)| colors.is_some())
                });
            if !typed && (!CHANGES.contains(&effect.kind()) || read) {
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

// Not used by v5, not ported: _card, _spell, _asked, store_answers, _spots, _moves, _built, _names, _read_by_its_choice
// (`unread_effects` is `silent_parts`)

/// Where a part of a card is: the keys that lead to it, with the index in a list.
type Steps = Vec<(Sym, Option<usize>)>;

/// The lists whose items are parts a card may be without.
const PARTS: [&str; 9] = [
    "rules",
    "effects",
    "modes",
    "abilities",
    "costs",
    "then",
    "else",
    "instructions",
    "otherwise",
];

/// The parts of a card, an outer one before those in it.
fn parts_of_card(node: &Ir, steps: &mut Steps, found: &mut Vec<(Sym, Steps)>) {
    for (key, value) in node.entries() {
        for (index, item) in value.items().iter().enumerate() {
            steps.push((*key, Some(index)));
            if PARTS.contains(&key.as_str()) && item.has("kind") {
                found.push((text_of(item.get("kind")), steps.clone()));
            }
            parts_of_card(item, steps, found);
            steps.pop();
        }
        if value.is_map() {
            steps.push((*key, None));
            parts_of_card(value, steps, found);
            steps.pop();
        }
    }
}
/// The card with the item at `steps` taken out of its list. A rule or an effect leaves one that does nothing in its place:
/// the others keep the place their moves and what is said of them are named by.
fn without(node: &Ir, steps: &[(Sym, Option<usize>)]) -> Ir {
    let [(key, index), rest @ ..] = steps else {
        return node.clone();
    };
    let held = node.get(key.as_str());
    let Some(index) = index else {
        return node.with(*key, without(held, rest));
    };
    let mut items = held.items().to_vec();
    if rest.is_empty() {
        match key.as_str() {
            "rules" => items[*index] = ir!({"kind": "rulesMarker", "text": ""}),
            "effects" | "then" | "else" | "instructions" | "otherwise" => {
                items[*index] = ir!({"kind": "storeDecision"});
            }
            _ => {
                items.remove(*index);
            }
        }
    } else {
        items[*index] = without(&items[*index], rest);
    }
    node.with(*key, Ir::list(items))
}

/// The parts of `card` the net says nothing of and does nothing with, `kind@path`: the net of `around` with four copies of
/// it is the same without the part. A measure for a person to read, made when a card is migrated: a part may be the same
/// because `around` never lets it matter (give it creatures, lands and mana), or because another rule of the net holds what
/// it says. One net per part: slow, and never made for a game.
pub fn silent_parts(card: &Ir, around: &[Ir], breath: &crate::stop::Breath) -> Vec<Sym> {
    let made = |card: &Ir| {
        let mut deck = vec![card.clone(); 4];
        deck.extend_from_slice(around);
        let net = super::builder::build_petri_net(&deck, around, false, 0, None, breath);
        let mut moves: Vec<String> = net
            .transitions
            .values()
            .map(|t| t.to_ir().json(true))
            .collect();
        moves.sort_unstable();
        let mut families: Vec<_> = net.families.iter().map(|(k, n)| (*k, *n)).collect();
        families.sort_unstable();
        let told: Vec<Sym> = net
            .unread
            .get(&text_of(card.get("name")))
            .cloned()
            .unwrap_or_default();
        (moves, families, told)
    };
    let (moves, families, told) = made(card);
    let mut parts = vec![];
    parts_of_card(card, &mut vec![], &mut parts);
    let mut silent: Vec<(Sym, Steps)> = vec![];
    for (kind, steps) in parts {
        if silent.iter().any(|(_, outer)| steps.starts_with(outer)) {
            continue; // the whole of what it is in is lost
        }
        let path = steps
            .iter()
            .map(|(key, index)| index.map_or(key.to_string(), |n| format!("{key}[{n}]")))
            .collect::<Vec<_>>()
            .join(".");
        // told of the part, of the rule it is in, or of what it holds (whose other parts are asked in their turn)
        let said = told.iter().any(|t| {
            let at = t.as_str().split('@').nth(1).unwrap_or_default();
            !at.is_empty()
                && (path == at
                    || path.starts_with(&format!("{at}."))
                    || at.starts_with(&format!("{path}.")))
        });
        if said {
            continue;
        }
        let (other, others, _) = made(&without(card, &steps));
        if other == moves && others == families {
            silent.push((sym!("{kind}@{path}"), steps));
        }
    }
    silent.into_iter().map(|(said, _)| said).collect()
}
