//! `Search your library for an instant card with mana value 3, ... . Then
//! repeat this process for instant cards with mana values 2 and 1.`: the
//! process is the first sentence, performed again once per stated value with
//! that value in place of its own (CR 608.2c).
//!
//! ```text
//! Process  := "Search" ... ("a" | "an") NOUN "card" "with" "mana" "value" N "," ... "."
//! Restated := ["Then"] "repeat" "this" "process" "for" NOUN "cards"
//!             "with" "mana" ("value" | "values") N ("," N)* [[","] "and" N] "."
//! ```
//!
//! The restatement must name the very cards of the process, plural, and
//! change nothing but the value. The result is the same program with the
//! process written out once per value; the shared program parent reads it.
//! Anything else (another noun, a process with targets) is not claimed.
use crate::oracle::model::RecognizedEntity;

fn is(tokens: &[RecognizedEntity], index: usize, word: &str) -> bool {
    tokens
        .get(index)
        .is_some_and(|token| token.raw.eq_ignore_ascii_case(word))
}

fn phrase(tokens: &[RecognizedEntity], index: usize, words: &[&str]) -> bool {
    words
        .iter()
        .enumerate()
        .all(|(offset, word)| is(tokens, index + offset, word))
}

fn mana_value(token: &RecognizedEntity) -> Option<u32> {
    token.raw.parse().ok()
}

/// The noun phrase of the process, `[NOUN ..] card`, and the position of
/// its mana value.
fn searched_cards(process: &[RecognizedEntity]) -> Option<(&[RecognizedEntity], usize)> {
    let start = process
        .iter()
        .position(|token| matches!(token.raw.as_str(), "a" | "an"))?
        + 1;
    let end = (start..process.len()).find(|index| is(process, *index, "card"))?;
    let value = end + 4;
    (phrase(process, end + 1, &["with", "mana", "value"])
        && mana_value(process.get(value)?).is_some()
        && is(process, value + 1, ","))
    .then_some((&process[start..=end], value))
}

/// `N`, `N and N`, `N, N, and N` up to the final period.
fn restated_values(tokens: &[RecognizedEntity]) -> Option<Vec<&RecognizedEntity>> {
    let mut values = Vec::new();
    let mut expects_value = true;
    let mut last = false;
    for token in tokens {
        match token.raw.to_ascii_lowercase().as_str() {
            "," if !expects_value && !last => expects_value = true,
            "and" if !last && !values.is_empty() => {
                last = true;
                expects_value = true;
            }
            _ if expects_value && mana_value(token).is_some() => {
                values.push(token);
                expects_value = false;
            }
            _ => return None,
        }
    }
    // Two values or more are joined by `and`.
    (!values.is_empty() && !expects_value && last == (values.len() > 1)).then_some(values)
}

/// The ability with its repeated search written out, or nothing when the
/// text is another construct. The process is the ability's first sentence
/// and the restatement its second one, so `this process` names one search.
pub(in crate::oracle::canonical) fn expand_restated_search_process(
    tokens: &[RecognizedEntity],
) -> Option<ExpandedSearchProcess> {
    let first = tokens.first()?.index;
    let process_end = tokens.iter().position(|token| token.raw == ".")? + 1;
    let process = &tokens[..process_end];
    // A target would be declared once for the whole spell (CR 601.2c); a
    // quotation, a choice or an outcome would belong to one repetition.
    if !phrase(process, 0, &["search", "your", "library", "for"])
        || process.iter().any(|token| {
            ["target", "\"", "(", "may", "if", "x"]
                .iter()
                .any(|word| token.raw.eq_ignore_ascii_case(word))
        })
    {
        return None;
    }
    let (noun, value) = searched_cards(process)?;
    let then = usize::from(is(tokens, process_end, "then"));
    let mut position = process_end + then;
    if !phrase(tokens, position, &["repeat", "this", "process", "for"]) {
        return None;
    }
    position += 4;
    for (offset, token) in noun.iter().enumerate() {
        let expected = if offset + 1 == noun.len() {
            "cards"
        } else {
            token.raw.as_str()
        };
        if !is(tokens, position + offset, expected) {
            return None;
        }
    }
    position += noun.len();
    if !phrase(tokens, position, &["with", "mana"])
        || !(is(tokens, position + 2, "value") || is(tokens, position + 2, "values"))
    {
        return None;
    }
    position += 3;
    let end = position
        + tokens
            .get(position..)?
            .iter()
            .position(|token| token.raw == ".")?;
    let values = restated_values(&tokens[position..end])?;
    let mut expanded = process.to_vec();
    for restated in values {
        expanded.extend_from_slice(&tokens[process_end..process_end + then]);
        let copy = expanded.len();
        expanded.extend_from_slice(process);
        expanded[copy + value] = restated.clone();
    }
    expanded.extend_from_slice(&tokens[end + 1..]);
    for (offset, token) in expanded.iter_mut().enumerate() {
        token.index = first + offset;
    }
    Some(ExpandedSearchProcess {
        tokens: expanded,
        unchanged: process_end,
    })
}

/// The written-out program. Only its first `unchanged` tokens keep their
/// position in the ability.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ExpandedSearchProcess {
    pub tokens: Vec<RecognizedEntity>,
    pub unchanged: usize,
}

#[cfg(test)]
#[path = "restated_search_process_tests.rs"]
mod tests;
