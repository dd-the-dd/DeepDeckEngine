use super::super::card_structure::CardStructurePlan;
use super::super::model::{AbilitySource, OracleCardParseRequest};
use super::normalize::normalize_oracle_encoding;

pub(crate) struct OracleDocument<'a> {
    pub face_id: Option<&'a str>,
    pub face_name: &'a str,
    pub face_type_line: &'a str,
    oracle_text: &'a str,
}

pub(crate) fn documents<'a>(
    request: &'a OracleCardParseRequest,
    structure: &CardStructurePlan,
) -> Vec<OracleDocument<'a>> {
    structure
        .parts
        .iter()
        .filter_map(|part| match part.face_index {
            Some(index) => {
                let face = &request.faces[index];
                Some(OracleDocument {
                    face_id: Some(face.id.as_str()),
                    face_name: &face.name,
                    face_type_line: &face.type_line,
                    oracle_text: &face.oracle_text,
                })
            }
            None => request
                .oracle_text
                .as_deref()
                .map(|oracle_text| OracleDocument {
                    face_id: None,
                    face_name: &request.card_name,
                    face_type_line: &request.type_line,
                    oracle_text,
                }),
        })
        .collect()
}

/// A mode line of the modal ability above it: a bullet (CR 700.2), a Spree
/// `+ COST` mode (CR 702.172a) or a pawprint mode (`{P} —`, CR 700.2i).
fn is_continuation_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with('\u{2022}') || trimmed.starts_with("+ ") || trimmed.starts_with("{P}")
}

/// CR 207.2c, 608.2c: an ability word line of an instant or sorcery whose
/// instruction replaces an earlier one with `instead` (`Metalcraft — Galvanic
/// Blast deals 4 damage instead if you control three or more artifacts.`)
/// is a sentence of the spell ability it amends, not an ability of its own.
/// The ability word has no rules meaning, so the amending sentence keeps
/// only its instruction. Returns that sentence.
fn replacing_ability_word_sentence<'a>(type_line: &str, line: &'a str) -> Option<&'a str> {
    if !["Instant", "Sorcery"]
        .iter()
        .any(|card_type| type_line.contains(card_type))
    {
        return None;
    }
    let (word, body) = line.trim().split_once(" \u{2014} ")?;
    if word.is_empty()
        || !word
            .chars()
            .all(|character| character.is_alphabetic() || matches!(character, ' ' | '\'' | '-'))
    {
        return None;
    }
    // `Threshold — If seven or more cards are in your graveyard, instead
    // destroy all creatures ...` (CR 207.2c, 608.2c): a preposed replacing
    // conditional amends the spell ability's previous instruction too. Its
    // `instead` opens the body after the condition's comma or closes the
    // sentence. A following sentence of the paragraph (`Creatures destroyed
    // this way can't be regenerated.`) stays with it; a second conditional
    // or a quoted ability is not this sentence.
    if let Some(conditional) = body.strip_prefix("If ") {
        let sentence = conditional
            .split_once(". ")
            .map_or(conditional, |(first, _)| first);
        let preposed = (sentence.contains(", instead ")
            || sentence
                .trim_end()
                .trim_end_matches('.')
                .ends_with(" instead"))
            && !sentence.contains(" if ")
            && !conditional.contains('"');
        return preposed.then_some(body);
    }
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut instead = false;
    for (index, character) in body.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        // A conditional of its own before `instead` (`Destroy that creature
        // if it has mana value 4 or less instead if ...`) is a separately
        // claimed amendment family, not this sentence.
        if !quoted
            && depth == 0
            && body[index..].starts_with("instead")
            && body[..index].ends_with(' ')
            && !body[..index].contains(" if ")
        {
            instead = true;
        }
    }
    let opens_trigger = ["When", "Whenever", "At "]
        .iter()
        .any(|head| body.starts_with(head));
    (instead && !opens_trigger).then_some(body)
}

/// The ability text names a die (`d20`, `six-sided`): the rows that follow
/// it are its results table, not separate abilities. A station threshold
/// row (`12+ | ...`) follows no die and keeps its own ability.
fn names_a_die(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word =
            word.trim_matches(|character: char| !character.is_alphanumeric() && character != '-');
        word.to_ascii_lowercase().ends_with("-sided")
            || word.strip_prefix('d').is_some_and(|faces| {
                !faces.is_empty() && faces.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

/// CR 706.3: a die roll's results table prints one row per line (`1—9 | ...`,
/// `20 | ...`, `15+ | ...`, `9 or less | ...`, `6 — ...`). The rows belong to
/// the ability that rolls the die; the effect grammar reads each row as the
/// conditional instruction of its results.
fn is_die_result_row_line(line: &str) -> bool {
    fn after_digits(text: &str) -> Option<&str> {
        let count = text.bytes().take_while(u8::is_ascii_digit).count();
        (count > 0).then(|| &text[count..])
    }
    let Some(rest) = after_digits(line) else {
        return false;
    };
    let rest = if let Some(after) = rest
        .strip_prefix('\u{2014}')
        .or_else(|| rest.strip_prefix('-'))
        .and_then(after_digits)
    {
        after
    } else if let Some(after) = rest.strip_prefix('+') {
        after
    } else if let Some(after) = rest.strip_prefix(" or ") {
        let Some(after) = ["less", "lower", "more", "higher", "greater"]
            .iter()
            .find_map(|word| after.strip_prefix(word))
            .or_else(|| after_digits(after))
        else {
            return false;
        };
        after
    } else {
        rest
    };
    let rest = rest.trim_start();
    rest.starts_with('|') || rest.starts_with('\u{2014}')
}

/// CR 207.2: reminder text has no rules meaning. A line that is exactly one
/// balanced parenthetical therefore carries no ability of its own. Text that
/// follows real ability text is not covered: it stays with that ability.
pub(crate) fn is_reminder_only_line(text: &str) -> bool {
    let text = text.trim();
    if !text.starts_with('(') || !text.ends_with(')') {
        return false;
    }
    let mut depth = 0_usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = match depth.checked_sub(1) {
                    Some(depth) => depth,
                    None => return false,
                };
                if depth == 0 && index + ch.len_utf8() != text.len() {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

pub(crate) fn split_abilities(document: &OracleDocument<'_>) -> Vec<AbilitySource> {
    let lines = normalize_oracle_encoding(document.oracle_text)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut abilities: Vec<AbilitySource> = Vec::new();
    for (line_index, line) in lines.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if (is_continuation_line(line)
            || (is_die_result_row_line(line.trim_start())
                && abilities
                    .last()
                    .is_some_and(|previous| names_a_die(&previous.text))))
            && let Some(previous) = abilities.last_mut()
        {
            previous.text.push('\n');
            previous.text.push_str(line);
            previous.line_end = line_index;
            continue;
        }
        if let Some(sentence) = replacing_ability_word_sentence(document.face_type_line, line)
            && let Some(previous) = abilities
                .last_mut()
                .filter(|previous| !is_reminder_only_line(&previous.text))
        {
            previous.text.push(' ');
            previous.text.push_str(sentence);
            previous.line_end = line_index;
            continue;
        }
        for text in triggered_ability_paragraph_parts(document.face_type_line, line) {
            abilities.push(AbilitySource {
                face_id: document.face_id.map(ToOwned::to_owned),
                text: text.to_string(),
                line_start: line_index,
                line_end: line_index,
            });
        }
    }
    abilities
}

/// CR 603.1: a triggered ability is one `When`/`Whenever`/`At` sentence and
/// the instructions after it. In a permanent's paragraph that already opened
/// a triggered ability, a later sentence that starts `When|Whenever this ...`
/// outside any quotation or reminder is a second triggered ability of the same object
/// (Animate Dead's `When this Aura leaves the battlefield, ...`), not an
/// instruction of the first. A reflexive `When you do` names no source and
/// stays inside; instants and sorceries keep every sentence in their spell
/// ability, where such a sentence would create a delayed trigger.
fn triggered_ability_paragraph_parts<'a>(type_line: &str, line: &'a str) -> Vec<&'a str> {
    let spell_face = ["Instant", "Sorcery"]
        .iter()
        .any(|card_type| type_line.contains(card_type));
    let opens_trigger = ["When ", "Whenever ", "At "]
        .iter()
        .any(|introducer| line.starts_with(introducer));
    if spell_face || !opens_trigger {
        return vec![line];
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    // A reminder's own `When this token ...` describes another object.
    let mut reminder_depth = 0usize;
    for (index, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '\u{201C}' => quoted = true,
            '\u{201D}' => quoted = false,
            '(' => reminder_depth += 1,
            ')' => reminder_depth = reminder_depth.saturating_sub(1),
            '.' if !quoted && reminder_depth == 0 => {
                let rest = &line[index + 1..];
                if [" When this ", " Whenever this "]
                    .iter()
                    .any(|introducer| rest.starts_with(introducer))
                {
                    parts.push(&line[start..=index]);
                    start = index + 2;
                }
            }
            _ => {}
        }
    }
    parts.push(&line[start..]);
    parts
}
