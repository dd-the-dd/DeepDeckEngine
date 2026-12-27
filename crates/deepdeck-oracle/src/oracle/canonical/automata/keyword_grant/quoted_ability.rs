//! A quoted ability granted to an object (CR 113.1, 604.1):
//!
//! ```text
//! KeywordList   := Atom (("," ["and"] | "and") Atom)*      (shared keyword list)
//! Atom          := keyword | QuotedAbility
//! QuotedAbility := Open <one complete ability of the granted object> Close
//! Open/Close    := '"' '"' | '“' '”' | "'" "'" | '‘' '’'
//! ```
//!
//! A quoted ability may itself grant or create something with a quoted
//! ability; Oracle prints that inner level with single quotation marks
//! (`gains "... token with 'This token gets ...'"`). Both levels are the same
//! slot: the inner quote is compiled by the same recursive pipeline.
//!
//! The quoted text is an ability of the object that gains it, so it is compiled
//! by the ordinary ability pipeline as a face of its own: `this creature` inside
//! the quote is the granted object, never the granting source. The child is
//! all-or-nothing; a quote with any non-canonical ability is a failure that
//! carries the inner diagnostic.
use super::super::super::{ChildOutcome, MachineResult, OracleTokenCursor};
use super::super::source_text;
use serde_json::Value;

/// One complete compiled ability of the granted object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct QuotedAbilityNode {
    pub rule: Value,
}

/// Type line used to compile the quote when the grant does not fix a narrower
/// one. A granted ability belongs to a permanent; the printed noun inside the
/// quote still has to agree with it.
pub(in crate::oracle::canonical) const GRANTED_OBJECT_TYPE_LINE: &str = "Creature";

thread_local! {
    /// The name the effect gives the object whose quoted abilities are being
    /// read (`create Galactus, a legendary ... token with "Whenever Galactus
    /// attacks, ..."`): a name in an object's own ability names that object
    /// (CR 201.5). One quote level only: the slot is empty while the quote
    /// itself is compiled, so a nested quote's object never inherits it.
    static QUOTED_ABILITY_HOLDER_NAME: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// The type line of the object a quote is granted to when the grant's
    /// subject is the ability source itself (`it loses "enchant ..." and
    /// gains "enchant ..."` on an Aura): the quote is a rule of that face, so
    /// its keyword envelopes (Enchant on an Aura, CR 702.5a) are checked
    /// against the source's own type line. Empty for any other grantee, which
    /// keeps `GRANTED_OBJECT_TYPE_LINE`. One quote level only, like the name.
    static QUOTED_ABILITY_GRANTEE_TYPE_LINE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// The name of the face whose ability grants the quote being compiled
    /// (`Equipped creature has "... Return Trusty Boomerang to its owner's
    /// hand."`): inside the quote that name denotes the granting source, not
    /// the object holding the ability (CR 113.2c, 201.5). One quote level
    /// only: a nested quote's grantor is the quote's own holder.
    static GRANTING_SOURCE_NAME: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// The name of the source granting the quoted ability being compiled, if
/// the reader is inside one.
pub(in crate::oracle::canonical) fn granting_source_name() -> Option<String> {
    GRANTING_SOURCE_NAME.with(|slot| slot.borrow().clone())
}

/// Reads `read` with the ability source's face as the holder of every quoted
/// ability read directly inside it. `None` (no face known) keeps the default.
pub(in crate::oracle::canonical) fn with_source_as_quoted_ability_grantee<T>(
    read: impl FnOnce() -> T,
) -> T {
    let face = crate::oracle::pipeline::source_face_type_line();
    let enclosing = QUOTED_ABILITY_GRANTEE_TYPE_LINE.with(|slot| slot.replace(face));
    let result = read();
    QUOTED_ABILITY_GRANTEE_TYPE_LINE.with(|slot| *slot.borrow_mut() = enclosing);
    result
}

/// The type line a characteristic-change grant compiles its quotes with: the
/// source face when the grantee is the source, otherwise the default.
pub(in crate::oracle::canonical) fn quoted_ability_grantee_type_line() -> String {
    QUOTED_ABILITY_GRANTEE_TYPE_LINE
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(|| GRANTED_OBJECT_TYPE_LINE.to_string())
}

/// Reads `read` with `name` as the name of the object every quoted ability
/// read directly inside it belongs to; restores the enclosing slot after.
pub(in crate::oracle::canonical) fn with_quoted_ability_holder_name<T>(
    name: Option<&str>,
    read: impl FnOnce() -> T,
) -> T {
    let enclosing = QUOTED_ABILITY_HOLDER_NAME.with(|slot| slot.replace(name.map(str::to_string)));
    let result = read();
    QUOTED_ABILITY_HOLDER_NAME.with(|slot| *slot.borrow_mut() = enclosing);
    result
}

/// The closing marks accepted for an opening quotation mark, or `None` when
/// the token does not open a quoted ability.
fn quote_closers(open: &str) -> Option<&'static [&'static str]> {
    match open {
        "\"" => Some(&["\""]),
        "\u{201C}" => Some(&["\u{201D}", "\""]),
        "'" => Some(&["'", "\u{2019}"]),
        "\u{2018}" => Some(&["\u{2019}", "'"]),
        _ => None,
    }
}

/// Whether the cursor stands on the opening mark of a quoted ability.
pub(in crate::oracle::canonical) fn quoted_ability_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| quote_closers(raw).is_some())
}

/// Reads a quote that holds exactly one item of the caller's grammar
/// (`"Ward—Pay 2 life."`): open mark, the item, an optional inner period,
/// and the matching close mark. Transactional: on any mismatch the cursor is
/// untouched and `NoMatch` lets the caller compile the quote as an ability.
/// An item reader that committed (`"Ward—<unsupported cost>"`) owns the
/// quote: its failure is returned as `Committed`, never swallowed.
pub(in crate::oracle::canonical) fn recognize_quoted_single_item<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> ChildOutcome<T>,
) -> ChildOutcome<T> {
    let mut trial = cursor.clone();
    trial.enter("quoted-item.open");
    let Some(open) = trial.peek().map(str::to_string) else {
        return ChildOutcome::NoMatch(trial.fail("an opening quotation mark"));
    };
    let Some(closers) = quote_closers(&open) else {
        return ChildOutcome::NoMatch(trial.fail("an opening quotation mark"));
    };
    if let Err(failure) = trial.consume(&open) {
        return ChildOutcome::NoMatch(failure);
    }
    let item = match read(&mut trial) {
        ChildOutcome::Matched(item) => item,
        ChildOutcome::NoMatch(failure) => return ChildOutcome::NoMatch(failure),
        ChildOutcome::Committed(failure) => return ChildOutcome::Committed(failure),
    };
    if trial.peek() == Some(".")
        && let Err(failure) = trial.consume(".")
    {
        return ChildOutcome::NoMatch(failure);
    }
    trial.enter("quoted-item.close");
    let Some(close) = trial
        .peek()
        .filter(|word| closers.contains(word))
        .map(str::to_string)
    else {
        return ChildOutcome::NoMatch(trial.fail("the closing quotation mark after one item"));
    };
    if let Err(failure) = trial.consume(&close) {
        return ChildOutcome::NoMatch(failure);
    }
    *cursor = trial;
    ChildOutcome::Matched(item)
}

/// Compiles the quote opening at the cursor and consumes both quotation marks.
pub(in crate::oracle::canonical) fn recognize_quoted_ability(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
) -> MachineResult<QuotedAbilityNode> {
    let mut rules = recognize_quoted_ability_body(cursor, granted_type_line, false)?;
    Ok(QuotedAbilityNode {
        rule: rules.pop().expect("a single-ability quote holds one rule"),
    })
}

/// Compiles a quote that may hold several abilities of the object it
/// describes (an emblem's `"You may cast ... . If a spell cast this way
/// would ..., exile it instead."`, CR 114.4): each is a complete canonical
/// ability of the same pipeline, in printed order. All-or-nothing like the
/// single quote: one non-canonical ability fails the whole quote.
pub(in crate::oracle::canonical) fn recognize_quoted_ability_list(
    cursor: &mut OracleTokenCursor<'_>,
    holder_type_line: &str,
) -> MachineResult<Vec<Value>> {
    recognize_quoted_ability_body(cursor, holder_type_line, true)
}

fn recognize_quoted_ability_body(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
    several: bool,
) -> MachineResult<Vec<Value>> {
    cursor.enter("quoted-ability.open");
    let open = cursor
        .peek()
        .ok_or_else(|| cursor.fail("an opening quotation mark"))?
        .to_string();
    let closers = quote_closers(&open).ok_or_else(|| cursor.fail("an opening quotation mark"))?;
    cursor.consume(&open)?;
    let start = cursor.position();
    let mut length = 0;
    while cursor
        .peek_ahead(length)
        .is_some_and(|word| !closers.contains(&word))
    {
        length += 1;
    }
    cursor.enter("quoted-ability.close");
    let close = cursor
        .peek_ahead(length)
        .filter(|word| closers.contains(word))
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a closing quotation mark after one granted ability"))?;
    let mut end = start + length;
    // American punctuation places a list comma inside the closing quote.
    let trailing_comma = end > start + 1 && cursor.token_slice(start, end)[length - 1].raw == ",";
    if trailing_comma {
        end -= 1;
    }
    cursor.enter("quoted-ability.body");
    cursor.require(end > start, "a granted ability inside the quotation marks")?;
    let body = cursor.token_slice(start, end);
    let mut text =
        granted_loyalty_ability_text(body, granted_type_line).unwrap_or_else(|| source_text(body));
    // The granted ability's last sentence may close inside a nested quote
    // (`... with 'This token gets ....'`): that period already ends it.
    let closed_in_nested_quote = matches!(
        body,
        [.., period, close]
            if period.raw == "." && matches!(close.raw.as_str(), "'" | "\u{2019}" | "\u{201D}")
    );
    if !text.ends_with('.') && !closed_in_nested_quote {
        text.push('.');
    }
    // The holder's given name answers this level only (see the slot).
    let holder = QUOTED_ABILITY_HOLDER_NAME.with(|slot| slot.take());
    let grantee = QUOTED_ABILITY_GRANTEE_TYPE_LINE.with(|slot| slot.take());
    // The face compiling this quote is its grantor; a holder that has the
    // same name is named through its own link instead.
    let granting = crate::oracle::pipeline::source_face_name()
        .filter(|name| holder.as_deref() != Some(name.as_str()));
    let enclosing_granting = GRANTING_SOURCE_NAME.with(|slot| slot.replace(granting));
    let result = crate::oracle::parse_oracle_card(crate::oracle::OracleCardParseRequest {
        card_name: holder
            .clone()
            .unwrap_or_else(|| "Quoted Ability Holder".to_string()),
        type_line: granted_type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(text),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    QUOTED_ABILITY_HOLDER_NAME.with(|slot| *slot.borrow_mut() = holder);
    QUOTED_ABILITY_GRANTEE_TYPE_LINE.with(|slot| *slot.borrow_mut() = grantee);
    GRANTING_SOURCE_NAME.with(|slot| *slot.borrow_mut() = enclosing_granting);
    let rules = match result.abilities.as_slice() {
        [ability] if ability.status == "canonical" && ability.rule.is_some() => {
            vec![ability.rule.clone().expect("checked canonical rule")]
        }
        [ability] => {
            let inner = ability
                .diagnostics
                .first()
                .map(|diagnostic| diagnostic.message.as_str())
                .unwrap_or("not a canonical ability");
            return Err(cursor.fail(&format!(
                "one complete canonical granted ability (inner: {inner})"
            )));
        }
        abilities if several && !abilities.is_empty() => {
            let mut rules = Vec::with_capacity(abilities.len());
            for ability in abilities {
                match ability.rule.as_ref() {
                    Some(rule) if ability.status == "canonical" => rules.push(rule.clone()),
                    _ => {
                        let inner = ability
                            .diagnostics
                            .first()
                            .map(|diagnostic| diagnostic.message.as_str())
                            .unwrap_or("not a canonical ability");
                        return Err(cursor.fail(&format!(
                            "every quoted ability complete and canonical (inner: {inner})"
                        )));
                    }
                }
            }
            rules
        }
        _ => {
            return Err(cursor.fail("exactly one ability inside the quotation marks"));
        }
    };
    cursor.advance_to(start + length)?;
    cursor.consume(&close)?;
    Ok(rules)
}

/// A loyalty ability granted to a planeswalker prints its cost in brackets
/// (`"[+1]: Add {R}."`, CR 606.4); the planeswalker's own Oracle text writes
/// the same cost bare (`+1: ...`). Only a planeswalker grantee has loyalty
/// abilities, so any other grantee keeps the brackets and fails as written.
fn granted_loyalty_ability_text(
    body: &[crate::oracle::model::RecognizedEntity],
    granted_type_line: &str,
) -> Option<String> {
    if !granted_type_line
        .split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("Planeswalker"))
    {
        return None;
    }
    let [open, rest @ ..] = body else {
        return None;
    };
    if open.raw != "[" {
        return None;
    }
    let close = rest.iter().position(|token| token.raw == "]")?;
    let (cost, after) = rest.split_at(close);
    let [_, colon, effect @ ..] = after else {
        return None;
    };
    if cost.is_empty() || colon.raw != ":" || effect.is_empty() {
        return None;
    }
    Some(format!("{}: {}", source_text(cost), source_text(effect)))
}

/// A quoted ability that ends with its own period closes the enclosing
/// sentence as well (`gains "...draw a card."`): the printed period sits inside
/// the quotation marks, so a parent that would consume a sentence terminator
/// must treat that quote as the terminator instead of requiring a second one.
pub(in crate::oracle::canonical) fn quoted_sentence_just_closed(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    // Nested quotes close together (`... control.'"`): every closing mark
    // directly after the period belongs to that one printed terminator.
    let previous = cursor.token_slice(0, cursor.position());
    let closing = previous
        .iter()
        .rev()
        .take_while(|token| matches!(token.raw.as_str(), "\"" | "\u{201D}" | "'" | "\u{2019}"))
        .count();
    closing > 0
        && previous
            .len()
            .checked_sub(closing + 1)
            .is_some_and(|index| previous[index].raw == ".")
}
