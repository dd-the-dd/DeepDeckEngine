//! A colour-setting characteristic over objects in every zone (CR 105.2c,
//! 105.3, 613.1e): the coordinated subject names cards outside the
//! battlefield, spells and permanents, so one effect changes the colours of
//! objects the battlefield static layer alone cannot reach.
//!
//! ```text
//! Ability   := ["all"] Member (Sep Member)* "are" Colors "."
//! Member    := "cards" ("that" "aren't" | "not") "on" "the" "battlefield"
//!            | "spells" | "permanents"
//! Sep       := "," | "and" | "," "and"
//! Colors    := "colorless" | COLOR (Sep COLOR)*
//!            | "the" "chosen" "color" ["in" "addition" "to" "their" "other" "colors"]
//! ```
//!
//! The card member is the frame's discriminator: without it the subject is
//! an ordinary battlefield or spell subject other frames own. Each member is
//! read once. Cards and spells lower to `setCardColors` / `addCardColors`
//! over a card population (`cardsOutsideBattlefield` without an owner,
//! `spellsOnStack`); permanents lower to the battlefield `setColor` /
//! `setStoredColor` / `addColor` modifiers of the same colours.
use super::super::*;
use crate::oracle::characteristic_vocabulary::lookup_card_color;
use crate::oracle::syntax::AbilityInput;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CrossZoneMember {
    CardsOutsideBattlefield,
    Spells,
    Permanents,
}

/// Whether the ability opens with a coordinated subject containing the
/// `cards that aren't on the battlefield` member before its `are` copula.
pub(in crate::oracle::canonical) fn cross_zone_color_subject_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
    };
    // The copula closes the subject; a subject without one (`... have
    // flash`) belongs to the card-population readers.
    let Some(copula) = (0..20)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some_and(|raw| raw != "."))
        .find(|offset| word(*offset, "are"))
    else {
        return false;
    };
    (0..copula).any(|offset| {
        word(offset, "cards")
            && ((word(offset + 1, "that") && word(offset + 2, "aren't")) || word(offset + 1, "not"))
    })
}

/// The whole static ability, once `cross_zone_color_subject_starts` holds.
/// The frame is committed from its first token: a failure is the ability's.
pub(in crate::oracle::canonical) fn parse_cross_zone_color_static(
    input: &AbilityInput<'_>,
) -> StaticContinuousParseAttempt {
    let mut cursor = OracleTokenCursor::new("cross-zone-color", input.tokens);
    match read_cross_zone_color(&mut cursor) {
        Ok(modifiers) => {
            let trace = cursor
                .transitions()
                .iter()
                .map(|transition| transition.state)
                .collect::<Vec<_>>()
                .join(" -> ");
            StaticContinuousParseAttempt::Parsed(draft(
                json!({
                    "kind": "staticAbility",
                    "source": self_ref(),
                    "activeWhile": active_while_static_zone(None),
                    "modifiers": modifiers,
                }),
                &[
                    "Read the coordinated cross-zone subject (cards, spells, permanents)",
                    "Read the colour predicate after the copula",
                    "Lower cards and spells to one card-population colour effect and permanents to the battlefield colour modifier",
                    &trace,
                ],
            ))
        }
        Err(failure) => StaticContinuousParseAttempt::Rejected(failure),
    }
}

fn read_cross_zone_color(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<Vec<Value>> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
    };
    cursor.enter("cross-zone-color.subject");
    if word(cursor, 0, "all") {
        cursor.consume("all")?;
    }
    let mut members = Vec::new();
    loop {
        cursor.enter("cross-zone-color.member");
        let member = if word(cursor, 0, "cards") {
            cursor.consume("cards")?;
            if word(cursor, 0, "not") {
                cursor.consume("not")?;
            } else {
                cursor.consume("that")?;
                cursor.require(
                    word(cursor, 0, "aren't"),
                    "`aren't` before `on the battlefield`",
                )?;
                cursor.advance_to(cursor.position() + 1)?;
            }
            cursor.consume_phrase(&["on", "the", "battlefield"])?;
            CrossZoneMember::CardsOutsideBattlefield
        } else if word(cursor, 0, "spells") {
            cursor.consume("spells")?;
            CrossZoneMember::Spells
        } else {
            cursor.consume("permanents")?;
            CrossZoneMember::Permanents
        };
        cursor.require(!members.contains(&member), "each subject member once")?;
        members.push(member);
        cursor.enter("cross-zone-color.separator");
        if cursor.peek() == Some(",") {
            cursor.consume(",")?;
            if word(cursor, 0, "and") {
                cursor.consume("and")?;
            }
        } else if word(cursor, 0, "and") {
            cursor.consume("and")?;
        } else {
            break;
        }
    }
    cursor.require(
        members.contains(&CrossZoneMember::CardsOutsideBattlefield),
        "a subject naming the cards outside the battlefield",
    )?;
    cursor.enter("cross-zone-color.copula");
    cursor.consume("are")?;
    let (colors, additive) = read_cross_zone_colors(cursor)?;
    cursor.enter("cross-zone-color.terminator");
    cursor.consume(".")?;
    cursor.require(cursor.peek().is_none(), "the end of the ability")?;

    let mut populations = Vec::new();
    if members.contains(&CrossZoneMember::CardsOutsideBattlefield) {
        // CR 400.1: every zone but the battlefield, of every owner.
        populations.push(json!({ "kind": "cardsOutsideBattlefield" }));
    }
    if members.contains(&CrossZoneMember::Spells) {
        populations.push(json!({ "kind": "spellsOnStack" }));
    }
    let cards = match populations.as_slice() {
        [single] => single.clone(),
        _ => json!({ "kind": "union", "sets": populations }),
    };
    let mut modifiers = vec![json!({
        "kind": if additive { "addCardColors" } else { "setCardColors" },
        "cards": cards,
        "colors": colors.clone(),
    })];
    if members.contains(&CrossZoneMember::Permanents) {
        let objects = json!({ "kind": "permanents", "where": null });
        modifiers.push(match (&colors, additive) {
            (_, true) => json!({ "kind": "addColor", "objects": objects, "colors": colors }),
            (Value::Array(_), false) => {
                json!({ "kind": "setColor", "objects": objects, "colors": colors })
            }
            (stored, false) => json!({
                "kind": "setStoredColor",
                "objects": objects,
                "decisionId": stored["decisionId"].clone(),
            }),
        });
    }
    Ok(modifiers)
}

/// The colours after the copula and whether they are added to the objects'
/// other colours (CR 105.3). `the chosen color` is the colour the source
/// stored as it entered; card composition binds it to that face's unique
/// `choose a color` producer or rejects the rule.
fn read_cross_zone_colors(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<(Value, bool)> {
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    cursor.enter("cross-zone-color.colors");
    if word(cursor, 0, "colorless") {
        cursor.consume("colorless")?;
        return Ok((json!([]), false));
    }
    if word(cursor, 0, "the") {
        cursor.consume_phrase(&["the", "chosen", "color"])?;
        let stored = json!({
            "kind": "storedColor",
            "decisionId": crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION,
        });
        if !word(cursor, 0, "in") {
            return Ok((stored, false));
        }
        cursor.enter("cross-zone-color.addition");
        cursor.consume_phrase(&["in", "addition", "to", "their", "other", "colors"])?;
        return Ok((stored, true));
    }
    let mut colors = Vec::new();
    loop {
        let raw = cursor
            .peek()
            .ok_or_else(|| cursor.fail("a color"))?
            .to_string();
        let color = lookup_card_color(&raw).ok_or_else(|| cursor.fail("a color"))?;
        cursor.consume(&raw)?;
        colors.push(json!(color.ir_symbol()));
        if cursor.peek() == Some(",") && lookup_next_color(cursor) {
            cursor.consume(",")?;
            if word(cursor, 0, "and") {
                cursor.consume("and")?;
            }
        } else if word(cursor, 0, "and") {
            cursor.consume("and")?;
        } else {
            break;
        }
    }
    if !word(cursor, 0, "in") {
        return Ok((Value::Array(colors), false));
    }
    cursor.enter("cross-zone-color.addition");
    cursor.consume_phrase(&["in", "addition", "to", "their", "other", "colors"])?;
    Ok((Value::Array(colors), true))
}

fn lookup_next_color(cursor: &OracleTokenCursor<'_>) -> bool {
    let next = if cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
    {
        2
    } else {
        1
    };
    cursor
        .peek_ahead(next)
        .and_then(lookup_card_color)
        .is_some()
}
