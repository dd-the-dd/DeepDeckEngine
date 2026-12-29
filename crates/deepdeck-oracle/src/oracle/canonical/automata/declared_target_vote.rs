//! `Choose target instant or sorcery spell. Starting with you, each player
//! votes for A or B. If A gets more votes, counter the spell. If B gets more
//! votes or the vote is tied, copy the spell. ...`: a vote that decides what
//! happens to a target declared by an earlier sentence (CR 601.2c, 701.38).
//!
//! The vote, its tally conditions and every consequence are shared readers.
//! Three things are only written differently here, and each is restated only
//! when the text proves it:
//!
//! - the turn-order words of a later sentence (`Starting with you,`), which
//!   the caller puts back on the one vote of the program (CR 701.38a);
//! - `counter|copy the spell`, when the ability declares exactly one target
//!   and that target is a spell: `that spell`;
//! - the written order of two outcomes that exclude each other: at most one
//!   of them is performed, so either may be read first. A countered spell is
//!   no antecedent of a later instruction; the outcome that keeps it is.
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::recognize_entities;

/// The restated readings, in the order they are tried.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct DeclaredTargetVote {
    pub readings: Vec<Vec<RecognizedEntity>>,
    /// Only the first `unchanged` tokens keep their position.
    pub unchanged: usize,
}

const TURN_ORDER: [&str; 4] = ["starting", "with", "you", ","];

fn phrase(tokens: &[RecognizedEntity], index: usize, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(offset, word)| {
        tokens
            .get(index + offset)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(word))
    })
}

/// Splits at every period; the last sentence must be closed.
fn sentences(tokens: &[RecognizedEntity]) -> Option<Vec<&[RecognizedEntity]>> {
    let sentences = tokens
        .split_inclusive(|token| token.raw == ".")
        .collect::<Vec<_>>();
    (sentences.last()?.last()?.raw == ".").then_some(sentences)
}

/// `the spell` as the object of `counter` or `copy` names the one declared
/// spell of the ability: `that spell`.
fn name_the_declared_spell(tokens: &mut [RecognizedEntity], declaration: &[RecognizedEntity]) {
    let one_target = tokens
        .iter()
        .filter(|token| token.raw.eq_ignore_ascii_case("target"))
        .count()
        == 1;
    let declares_a_spell = phrase(declaration, 0, &["choose", "target"])
        && phrase(
            declaration,
            declaration.len().saturating_sub(2),
            &["spell", "."],
        );
    if !one_target || !declares_a_spell {
        return;
    }
    let Some(that) = recognize_entities("that").into_iter().next() else {
        return;
    };
    for index in declaration.len()..tokens.len() {
        if (phrase(tokens, index, &["counter", "the", "spell"])
            || phrase(tokens, index, &["copy", "the", "spell"]))
            && tokens
                .get(index + 3)
                .is_some_and(|token| matches!(token.raw.as_str(), "." | ","))
        {
            let article = &mut tokens[index + 1];
            article.raw.clone_from(&that.raw);
            article.category.clone_from(&that.category);
            article.token_type.clone_from(&that.token_type);
        }
    }
}

/// The option of `If OPTION gets more votes[ or the vote is tied], ...`.
fn winning_option(sentence: &[RecognizedEntity]) -> Option<&str> {
    let option = sentence.get(1)?.raw.as_str();
    let tied = ["or", "the", "vote", "is", "tied", ","];
    (phrase(sentence, 0, &["if"])
        && phrase(sentence, 2, &["gets", "more", "votes"])
        && (phrase(sentence, 5, &[","]) || phrase(sentence, 5, &tied)))
    .then_some(option)
}

/// Whether the vote is between exactly the two options, one word each.
fn votes_between(vote: &[RecognizedEntity], first: &str, second: &str) -> bool {
    let words = |a: &str, b: &str| {
        phrase(
            vote,
            0,
            &["each", "player", "votes", "for", a, "or", b, "."],
        )
    };
    !first.eq_ignore_ascii_case(second) && (words(first, second) || words(second, first))
}

fn reindexed(mut tokens: Vec<RecognizedEntity>, first: usize) -> Vec<RecognizedEntity> {
    for (offset, token) in tokens.iter_mut().enumerate() {
        token.index = first + offset;
    }
    tokens
}

/// The program with its turn-order words taken out, or nothing when no
/// later sentence is a vote starting with the controller.
pub(in crate::oracle::canonical) fn restate_declared_target_vote(
    tokens: &[RecognizedEntity],
) -> Option<DeclaredTargetVote> {
    let first = tokens.first()?.index;
    // Quoted and parenthesized sentences belong to other frames.
    if tokens
        .iter()
        .any(|token| matches!(token.raw.as_str(), "\"" | "(" | "\u{201c}"))
    {
        return None;
    }
    let written = sentences(tokens)?;
    let vote = (1..written.len()).find(|index| {
        phrase(written[*index], 0, &TURN_ORDER)
            && phrase(
                written[*index],
                TURN_ORDER.len(),
                &["each", "player", "votes", "for"],
            )
    })?;
    let unchanged = written[..vote].iter().map(|part| part.len()).sum::<usize>();
    let mut restated = tokens[..unchanged].to_vec();
    restated.extend_from_slice(&tokens[unchanged + TURN_ORDER.len()..]);
    name_the_declared_spell(&mut restated, written[0]);
    let mut readings = vec![reindexed(restated.clone(), first)];

    // `If A gets more votes, ... . If B gets more votes[ or the vote is
    // tied], ... .[ You may choose new targets for the copy.]`
    let parts = sentences(&restated)?;
    let outcome = vote + 1;
    if let Some([one, other, rest @ ..]) = parts.get(outcome..)
        && let (Some(a), Some(b)) = (winning_option(one), winning_option(other))
        && votes_between(parts[vote], a, b)
        && match rest {
            [] => true,
            [amendment] => phrase(
                amendment,
                0,
                &[
                    "you", "may", "choose", "new", "targets", "for", "the", "copy", ".",
                ],
            ),
            _ => false,
        }
    {
        let mut swapped = parts[..outcome].concat();
        swapped.extend_from_slice(other);
        swapped.extend(rest.concat());
        swapped.extend_from_slice(one);
        readings.push(reindexed(swapped, first));
    }
    Some(DeclaredTargetVote {
        readings,
        unchanged,
    })
}

#[cfg(test)]
#[path = "declared_target_vote_tests.rs"]
mod tests;
