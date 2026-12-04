//! Partner abilities modify Commander deck construction and function before
//! the game begins (CR 702.124a). They have no in-game behavior, so they are
//! typed keywords of the object that the engine accepts without any effect.
//!
//! ```text
//! DeckKeyword := "partner" ["—" VARIANT]          CR 702.124h-i
//!              | "choose" "a" "background"        CR 702.124k
//!              | "doctor's" "companion"           CR 702.124m
//!              | "spell" "commander"              the card can be a commander
//!              [ "(" REMINDER ")" ]
//! ```
//!
//! `Partner with [name]` represents two abilities (CR 702.124j): the partner
//! ability naming its pair and an enters trigger. This frame reads the name
//! (every token up to the reminder or the end of the line) and the printed
//! reminder, whose short name must be a leading part of the printed name; the
//! effects parent composes the trigger through the ordinary ability parser.
//! Companion is not a partner ability: it grants a special action during the
//! game (CR 702.139a, 116.2g).
//!
//! A card's own deck-construction rules are read by the same frame:
//!
//! ```text
//! DeckRule := SOURCE "can" "be" "your" "commander" "."            CR 903.3d
//!           | "a" "deck" "can" "have" ("any" "number" | "up" "to" N)
//!             "of" "cards" "named" SOURCE "."                      CR 100.2a
//! ```
//!
//! `SOURCE` is the card's own name, linked by the lexical name resolver.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{LocalObjectReference, recognize_source_reference, source_reference_starts_at};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DeckConstructionKeyword {
    /// `partner` (CR 702.124h).
    Partner,
    /// `partner—[text]` (CR 702.124i); the variant names its pairing group.
    PartnerVariant(String),
    /// `choose a Background` (CR 702.124k).
    ChooseABackground,
    /// `Doctor's companion` (CR 702.124m).
    DoctorsCompanion,
    /// `Spell commander`: this card can be your commander (CR 903.3), and
    /// in Limited it can partner like a monocolored legend.
    SpellCommander,
    /// `partner with NAME` (CR 702.124j): the printed full name of the
    /// partner, as the enters trigger names the card to search for.
    PartnerWith { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeckKeywordState {
    Keyword,
    PartnerVariant,
    ReminderOrComplete,
    Reminder,
    Complete,
}

/// Normalized word: lowercase with a typographic apostrophe folded.
fn word(raw: &str) -> String {
    raw.replace('\u{2019}', "'").to_lowercase()
}

fn at_word(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| word(raw) == expected)
}

fn consume_words(cursor: &mut OracleTokenCursor<'_>, words: &[&str]) -> MachineResult<()> {
    for (offset, expected) in words.iter().enumerate() {
        cursor.require(
            at_word(cursor, offset, expected),
            "the printed partner ability name",
        )?;
    }
    cursor.advance_to(cursor.position() + words.len())
}

/// Whether the ability starts with a partner ability name (CR 702.124a).
pub(in crate::oracle::canonical) fn deck_construction_keyword_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    at_word(cursor, 0, "partner")
        || (at_word(cursor, 0, "choose")
            && at_word(cursor, 1, "a")
            && at_word(cursor, 2, "background"))
        || (at_word(cursor, 0, "doctor's") && at_word(cursor, 1, "companion"))
        || (at_word(cursor, 0, "spell") && at_word(cursor, 1, "commander"))
}

/// The printed renderings of each partner ability's reminder, word for word.
/// The first is the primary wording; the others are printed variants of the
/// same rule (CR 702.124h-i), each validated exactly. `partner with` has no
/// fixed wording: its reminder is the enters trigger and is read separately.
fn reminder_words(keyword: &DeckConstructionKeyword) -> &'static [&'static [&'static str]] {
    match keyword {
        DeckConstructionKeyword::Partner => &[
            &[
                "you",
                "can",
                "have",
                "two",
                "commanders",
                "if",
                "both",
                "have",
                "partner",
                ".",
            ],
            // The printing that spells out the pairing (`if they both have`).
            &[
                "you",
                "can",
                "have",
                "two",
                "commanders",
                "if",
                "they",
                "both",
                "have",
                "partner",
                ".",
            ],
        ],
        DeckConstructionKeyword::PartnerVariant(_) => &[&[
            "you",
            "can",
            "have",
            "two",
            "commanders",
            "if",
            "both",
            "have",
            "this",
            "ability",
            ".",
        ]],
        DeckConstructionKeyword::ChooseABackground => &[&[
            "you",
            "can",
            "have",
            "a",
            "background",
            "as",
            "a",
            "second",
            "commander",
            ".",
        ]],
        DeckConstructionKeyword::DoctorsCompanion => &[&[
            "you",
            "can",
            "have",
            "two",
            "commanders",
            "if",
            "the",
            "other",
            "is",
            "the",
            "doctor",
            ".",
        ]],
        DeckConstructionKeyword::SpellCommander => &[&[
            "this",
            "card",
            "can",
            "be",
            "your",
            "commander",
            ".",
            "in",
            "limited",
            ",",
            "it",
            "can",
            "partner",
            "like",
            "other",
            "monocolored",
            "legends",
            ".",
        ]],
        DeckConstructionKeyword::PartnerWith { .. } => &[],
    }
}

/// The reminder of `partner with NAME` (CR 702.124j): the enters trigger
/// naming the partner by a leading part of its printed name (`Trynn` for
/// `Trynn, Champion of Freedom`). The subject is the permanent's own type
/// noun; every other word is the rule's, so an altered effect fails here.
fn recognize_partner_with_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    name_words: &[String],
) -> MachineResult<()> {
    cursor.enter("keyword.partner-with.reminder");
    cursor.consume("(")?;
    let expectation = "the canonical reminder of this partner ability";
    for (offset, expected) in ["when", "this"].iter().enumerate() {
        cursor.require(at_word(cursor, offset, expected), expectation)?;
    }
    cursor.advance_to(cursor.position() + 2)?;
    cursor.enter("keyword.partner-with.reminder.subject");
    let noun = cursor
        .peek()
        .map(word)
        .ok_or_else(|| cursor.fail("the permanent type that enters"))?;
    cursor.require(
        noun == "permanent"
            || crate::oracle::characteristic_vocabulary::lookup_permanent_card_type(
                &noun,
                crate::oracle::characteristic_vocabulary::AcceptedForms::SingularOnly,
            )
            .is_some(),
        "the singular permanent type of the card that enters",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.partner-with.reminder.trigger");
    let trigger = ["enters", ",", "target", "player", "may", "put"];
    for (offset, expected) in trigger.iter().enumerate() {
        cursor.require(at_word(cursor, offset, expected), expectation)?;
    }
    cursor.advance_to(cursor.position() + trigger.len())?;
    cursor.enter("keyword.partner-with.reminder.name");
    let mut length = 0;
    while cursor
        .peek_ahead(length)
        .is_some_and(|raw| word(raw) != "into")
    {
        length += 1;
    }
    cursor.require(
        length > 0
            && length <= name_words.len()
            && (0..length).all(|offset| {
                cursor
                    .peek_ahead(offset)
                    .is_some_and(|raw| word(raw) == name_words[offset])
            }),
        "the partner's printed name or its leading words",
    )?;
    cursor.advance_to(cursor.position() + length)?;
    cursor.enter("keyword.partner-with.reminder.zones");
    let tail = [
        "into", "their", "hand", "from", "their", "library", ",", "then", "shuffle", ".",
    ];
    for (offset, expected) in tail.iter().enumerate() {
        cursor.require(at_word(cursor, offset, expected), expectation)?;
    }
    cursor.advance_to(cursor.position() + tail.len())?;
    cursor.consume(")")
}

/// Recognizes one complete partner ability line.
pub(in crate::oracle::canonical) fn recognize_deck_construction_keyword(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DeckConstructionKeyword> {
    let mut state = DeckKeywordState::Keyword;
    let mut keyword = None;
    let mut partner_name_words: Vec<String> = Vec::new();
    loop {
        state = match state {
            DeckKeywordState::Keyword => {
                cursor.enter("keyword.deck-construction.name");
                if at_word(cursor, 0, "partner") {
                    consume_words(cursor, &["partner"])?;
                    if at_word(cursor, 0, "with") {
                        cursor.enter("keyword.partner-with.name");
                        consume_words(cursor, &["with"])?;
                        let start = cursor.position();
                        let mut end = start;
                        while cursor
                            .peek_ahead(end - start)
                            .is_some_and(|raw| !matches!(raw, "(" | ")" | "." | ":" | ";" | "\""))
                        {
                            end += 1;
                        }
                        cursor.require(
                            end > start && end - start <= 8,
                            "the printed name of the partner card",
                        )?;
                        let name_tokens = cursor.token_slice(start, end);
                        partner_name_words =
                            name_tokens.iter().map(|token| word(&token.raw)).collect();
                        keyword = Some(DeckConstructionKeyword::PartnerWith {
                            name: super::source_text(name_tokens),
                        });
                        cursor.advance_to(end)?;
                        DeckKeywordState::ReminderOrComplete
                    } else if cursor.peek() == Some("\u{2014}") {
                        cursor.consume("\u{2014}")?;
                        DeckKeywordState::PartnerVariant
                    } else {
                        keyword = Some(DeckConstructionKeyword::Partner);
                        DeckKeywordState::ReminderOrComplete
                    }
                } else if at_word(cursor, 0, "spell") {
                    consume_words(cursor, &["spell", "commander"])?;
                    keyword = Some(DeckConstructionKeyword::SpellCommander);
                    DeckKeywordState::ReminderOrComplete
                } else if at_word(cursor, 0, "choose") {
                    consume_words(cursor, &["choose", "a", "background"])?;
                    keyword = Some(DeckConstructionKeyword::ChooseABackground);
                    DeckKeywordState::ReminderOrComplete
                } else {
                    consume_words(cursor, &["doctor's", "companion"])?;
                    keyword = Some(DeckConstructionKeyword::DoctorsCompanion);
                    DeckKeywordState::ReminderOrComplete
                }
            }
            DeckKeywordState::PartnerVariant => {
                // CR 702.124i: the variant is a short name such as `Friends
                // forever` or `Father & son`, never a sentence.
                cursor.enter("keyword.partner.variant");
                let start = cursor.position();
                let mut end = start;
                while cursor
                    .peek_ahead(end - start)
                    .is_some_and(|raw| !matches!(raw, "(" | ")" | "." | "," | ":" | ";" | "\""))
                {
                    end += 1;
                }
                cursor.require(
                    end > start && end - start <= 4,
                    "a short partner variant name (CR 702.124i)",
                )?;
                let name = cursor
                    .token_slice(start, end)
                    .iter()
                    .map(|token| token.raw.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                cursor.advance_to(end)?;
                keyword = Some(DeckConstructionKeyword::PartnerVariant(name));
                DeckKeywordState::ReminderOrComplete
            }
            DeckKeywordState::ReminderOrComplete => {
                cursor.enter("keyword.deck-construction.reminder-or-complete");
                match cursor.peek() {
                    None => DeckKeywordState::Complete,
                    Some("(") => DeckKeywordState::Reminder,
                    _ => return Err(cursor.fail("the partner ability reminder or end of input")),
                }
            }
            DeckKeywordState::Reminder => {
                cursor.enter("keyword.deck-construction.reminder");
                let renderings = reminder_words(
                    keyword
                        .as_ref()
                        .ok_or_else(|| cursor.fail("a recognized partner ability"))?,
                );
                if matches!(keyword, Some(DeckConstructionKeyword::PartnerWith { .. })) {
                    recognize_partner_with_reminder(cursor, &partner_name_words)?;
                } else {
                    cursor.consume("(")?;
                    // The primary wording decides the diagnostic: a variant
                    // that also fails reports the primary's expectation.
                    let matched = renderings.iter().find(|expected| {
                        expected
                            .iter()
                            .enumerate()
                            .all(|(offset, expected_word)| at_word(cursor, offset, expected_word))
                    });
                    let Some(expected) = matched.or(renderings.first()) else {
                        return Err(cursor.fail("a registered reminder of this partner ability"));
                    };
                    for (offset, expected_word) in expected.iter().enumerate() {
                        cursor.require(
                            at_word(cursor, offset, expected_word),
                            "the canonical reminder of this partner ability",
                        )?;
                    }
                    cursor.advance_to(cursor.position() + expected.len())?;
                    cursor.consume(")")?;
                }
                DeckKeywordState::Complete
            }
            DeckKeywordState::Complete => {
                cursor.enter("keyword.deck-construction.complete");
                cursor.finish()?;
                return cursor.require_value(keyword, "a recognized partner ability");
            }
        };
    }
}

/// A deck-construction rule printed on the card itself. It modifies deck
/// construction before the game and has no in-game behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DeckConstructionRule {
    /// `SOURCE can be your commander.` (CR 903.3d).
    CommanderEligibility,
    /// `A deck can have any number of cards named SOURCE.` (`None`) or `up
    /// to N cards named SOURCE` (CR 100.2a).
    CopyLimit { maximum: Option<i64> },
}

/// The lowercase words from the cursor to the end of the ability.
fn remaining_words(cursor: &OracleTokenCursor<'_>) -> Vec<String> {
    (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(word))
        .collect()
}

const COMMANDER_PREDICATE: [&str; 5] = ["can", "be", "your", "commander", "."];

/// Whether the ability is a deck-construction rule of the card itself: it
/// starts with `a deck can have`, or a source reference whose sentence is
/// `can be your commander.`.
pub(in crate::oracle::canonical) fn deck_construction_rule_starts(
    cursor: &OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> bool {
    if ["a", "deck", "can", "have"]
        .iter()
        .enumerate()
        .all(|(offset, expected)| at_word(cursor, offset, expected))
    {
        return true;
    }
    let words = remaining_words(cursor);
    source_reference_starts_at(cursor.position(), cursor.peek(), name_links, name_failure)
        && words.len() > COMMANDER_PREDICATE.len()
        && words[words.len() - COMMANDER_PREDICATE.len()..]
            .iter()
            .zip(COMMANDER_PREDICATE)
            .all(|(actual, expected)| actual == expected)
}

/// Reads one complete deck-construction rule of the card itself.
pub(in crate::oracle::canonical) fn recognize_deck_construction_rule(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<DeckConstructionRule> {
    let rule = if at_word(cursor, 0, "a") && at_word(cursor, 1, "deck") {
        cursor.enter("deck-construction.copy-limit");
        consume_words(cursor, &["a", "deck", "can", "have"])?;
        cursor.enter("deck-construction.copy-limit.quantity");
        let maximum = if at_word(cursor, 0, "any") {
            // `any number of cards`; a counted `up to seven cards` has no `of`.
            consume_words(cursor, &["any", "number", "of"])?;
            None
        } else {
            consume_words(cursor, &["up", "to"])?;
            let maximum = cursor
                .peek()
                .and_then(parse_number_word)
                .filter(|maximum| *maximum > 0);
            let maximum = cursor.require_value(maximum, "a positive number of copies")?;
            cursor.advance_to(cursor.position() + 1)?;
            Some(maximum)
        };
        cursor.enter("deck-construction.copy-limit.name");
        consume_words(cursor, &["cards", "named"])?;
        let named = recognize_source_reference(cursor, name_links, name_failure)?;
        cursor.require(
            named == LocalObjectReference::SourceSelf,
            "the card's own name after `named`",
        )?;
        cursor.enter("deck-construction.copy-limit.terminator");
        consume_words(cursor, &["."])?;
        DeckConstructionRule::CopyLimit { maximum }
    } else {
        cursor.enter("deck-construction.commander.subject");
        let subject = recognize_source_reference(cursor, name_links, name_failure)?;
        cursor.require(
            subject == LocalObjectReference::SourceSelf,
            "the card itself as the commander candidate",
        )?;
        cursor.enter("deck-construction.commander.predicate");
        consume_words(cursor, &COMMANDER_PREDICATE)?;
        DeckConstructionRule::CommanderEligibility
    };
    cursor.enter("deck-construction.complete");
    cursor.finish()?;
    Ok(rule)
}
