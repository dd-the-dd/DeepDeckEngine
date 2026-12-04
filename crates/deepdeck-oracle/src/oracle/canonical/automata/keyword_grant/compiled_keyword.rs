//! A keyword with a printed parameter granted to another object (CR 702.1,
//! 113.1):
//!
//! ```text
//! GrantedAtom := COUNT-KEYWORD Count                (toxic 1, annihilator 2, afflict 3)
//!              | TEMPLATE-KEYWORD Parameter         (bushido 2, training, outlast {1})
//!              | CATALOG-KEYWORD PrintedParameter   (equip {1}, equip Knight {0}, rampage 2)
//! Parameter   := ε | Count | MANA-COST | Count "—" MANA-COST
//! Count       := N | "X" WhereX                     (CR 107.3)
//! WhereX      := "," "where" "X" "is" NUMERIC-DEFINITION
//! PrintedParameter := ε | Count | [QUALITY{1,3}] MANA-COST
//! ```
//!
//! The atom names abilities of the object that gains it, exactly like a
//! quoted ability: the keyword's printed span is compiled by the ordinary
//! ability pipeline as one keyword ability of a granted object, so the
//! keyword's identity, its count and its instantiated template definition are
//! the ones a printed keyword line produces. Nothing is re-expanded here. A
//! template keyword yields every rule of its definition (CR 702.1: a keyword
//! may represent several abilities); a count keyword yields its keyword rule.
//!
//! A catalog keyword is any CR 702 keyword ability of the versioned mechanic
//! catalog that no typed list reader claims (`equip`, `rampage`, `mobilize`):
//! its lexeme and printed parameter form the same keyword line a card would
//! print, so the full printed keyword grammar decides what it means. The
//! catalog only delimits the item; it never makes a keyword parseable.
//!
//! A variable count `X` is defined by the printed `, where X is ...` that
//! follows it in the same frame: the shared where-X child delimits the
//! definition, and the compiled span carries it, so the keyword line binds X
//! with the shared numeric grammar (CR 107.3). The atom commits at its
//! lexeme: an unreadable parameter or a span the pipeline does not compile
//! canonically fails explicitly.
use super::super::super::{MachineResult, OracleTokenCursor};
use super::super::{
    KeywordTemplateParameter, NumericAtom, grantable_count_keyword_length, recognize_mana_cost,
    recognize_numeric_atom, recognize_where_x_definition, source_text, template_keyword_atom_head,
    where_x_definition_starts,
};
use super::QuotedAbilityNode;
use crate::oracle::ability_catalog::{AbilityCategory, match_catalog_mechanic};

/// How the parameter after a granted keyword's lexeme is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeadParameter {
    /// The parameter kind of a count or template keyword.
    Typed(KeywordTemplateParameter),
    /// A catalog keyword's printed parameter: a count, or an optional short
    /// quality and a mana cost (CR 702.6c `Equip [quality] {cost}`).
    Printed,
}

/// The head of a granted parameterized keyword at the cursor: its lexeme
/// length and how its parameter is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CompiledKeywordHead {
    lexeme: usize,
    parameter: HeadParameter,
}

pub(super) fn compiled_keyword_head(cursor: &OracleTokenCursor<'_>) -> Option<CompiledKeywordHead> {
    let remaining = cursor.token_slice(cursor.position(), usize::MAX);
    if let Some(lexeme) = grantable_count_keyword_length(remaining) {
        return Some(CompiledKeywordHead {
            lexeme,
            parameter: HeadParameter::Typed(KeywordTemplateParameter::Count),
        });
    }
    template_keyword_atom_head(remaining).map(|(lexeme, parameter)| CompiledKeywordHead {
        lexeme,
        parameter: HeadParameter::Typed(parameter),
    })
}

/// A CR 702 keyword ability of the mechanic catalog starting at the cursor
/// (CR 702.1). The caller asks only after every typed list reader declined
/// the item, so a parameterless keyword, Ward, protection or a landwalk
/// keeps its own typed atom.
pub(super) fn catalog_keyword_head(cursor: &OracleTokenCursor<'_>) -> Option<CompiledKeywordHead> {
    let tokens = cursor.token_slice(0, usize::MAX);
    let found = match_catalog_mechanic(tokens, cursor.position())?;
    (found.category == AbilityCategory::KeywordAbility).then_some(CompiledKeywordHead {
        lexeme: found.end_token - cursor.position(),
        parameter: HeadParameter::Printed,
    })
}

fn is_numeral(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("x")
        || (!raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()))
}

/// `N` (positive) or `X, where X is DEFINITION` (CR 107.3). The where-X
/// definition is delimited by the shared where-X child; the compiled
/// keyword line reads it again in the granted object's own frame.
fn read_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.granted-parameterized.count");
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => Ok(()),
        NumericAtom::VariableX => {
            cursor.enter("keyword.granted-parameterized.count.where-x");
            cursor.require(
                where_x_definition_starts(cursor),
                "`, where X is ...` defining the granted keyword's X in the same frame",
            )?;
            recognize_where_x_definition(cursor).map(|_| ())
        }
        NumericAtom::Integer(_) => {
            Err(cursor.fail("a positive literal count or a defined X for the granted keyword"))
        }
    }
}

fn read_fixed_mana_cost(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.granted-parameterized.mana-cost");
    let cost = recognize_mana_cost(cursor)?;
    cost.fixed_runtime_mana_value()
        .map_err(|error| cursor.fail(error.expected()))?;
    Ok(())
}

/// Words that never belong to a keyword's printed quality: list and frame
/// connectors, durations and conditions owned by the parent.
const NON_QUALITY_WORDS: &[&str] = &[
    "and", "or", "until", "for", "as", "where", "with", "if", "during", "this", "that", "each",
];

/// The length of a short quality before a mana cost (`Knight {0}`), or
/// `None` when no mana cost follows within three plain words.
fn quality_before_mana_cost(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let remaining = cursor.token_slice(cursor.position(), usize::MAX);
    let cost = remaining
        .iter()
        .take(4)
        .position(|token| token.token_type == "manaSymbol")?;
    remaining[..cost]
        .iter()
        .all(|token| {
            !token.raw.is_empty()
                && token
                    .raw
                    .chars()
                    .all(|character| character.is_alphanumeric() || character == '-')
                && !NON_QUALITY_WORDS
                    .iter()
                    .any(|word| token.raw.eq_ignore_ascii_case(word))
        })
        .then_some(cost)
}

/// A catalog keyword's printed parameter. Nothing is read when the next
/// token starts no parameter: the item is the lexeme alone.
fn read_printed_parameter(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.granted-printed.parameter");
    if cursor.peek().is_some_and(is_numeral) {
        return read_count(cursor);
    }
    if let Some(quality) = quality_before_mana_cost(cursor) {
        cursor.advance_to(cursor.position() + quality)?;
        cursor.enter("keyword.granted-printed.mana-cost");
        recognize_mana_cost(cursor)?;
    }
    Ok(())
}

/// Reads the atom at `head` and compiles its printed span as the granted
/// object's keyword ability.
pub(super) fn recognize_compiled_keyword(
    cursor: &mut OracleTokenCursor<'_>,
    head: CompiledKeywordHead,
    granted_type_line: &str,
) -> MachineResult<Vec<QuotedAbilityNode>> {
    cursor.enter("keyword.granted-parameterized.lexeme");
    let start = cursor.position();
    cursor.advance_to(start + head.lexeme)?;
    cursor.enter("keyword.granted-parameterized.parameter");
    match head.parameter {
        HeadParameter::Typed(KeywordTemplateParameter::None) => {}
        HeadParameter::Typed(KeywordTemplateParameter::Count) => read_count(cursor)?,
        HeadParameter::Typed(KeywordTemplateParameter::ManaCost) => read_fixed_mana_cost(cursor)?,
        HeadParameter::Typed(KeywordTemplateParameter::CountThenManaCost) => {
            read_count(cursor)?;
            cursor.consume("\u{2014}")?;
            read_fixed_mana_cost(cursor)?;
        }
        HeadParameter::Printed => read_printed_parameter(cursor)?,
    }
    let end = cursor.position();
    cursor.enter("keyword.granted-parameterized.compile");
    let text = source_text(cursor.token_slice(start, end));
    let result = crate::oracle::parse_oracle_card(crate::oracle::OracleCardParseRequest {
        card_name: "Granted Keyword Holder".to_string(),
        type_line: granted_type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(text),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    let rule = match result.abilities.as_slice() {
        [ability] if ability.status == "canonical" && ability.rule.is_some() => {
            ability.rule.clone().expect("checked canonical rule")
        }
        [ability] => {
            let inner = ability
                .diagnostics
                .first()
                .map(|diagnostic| diagnostic.message.as_str())
                .unwrap_or("not a canonical ability");
            return Err(cursor.fail(&format!(
                "one canonical keyword ability of the granted object (inner: {inner})"
            )));
        }
        _ => return Err(cursor.fail("exactly one keyword ability for the granted keyword")),
    };
    // A template keyword compiles to its expansion; the granted object gains
    // every rule of that definition, each keeping the keyword's provenance.
    let rules = crate::oracle::canonical::keyword_expansion_rules(&rule);
    cursor.require(
        !rules.is_empty(),
        "one or more rules for the granted keyword",
    )?;
    Ok(rules
        .into_iter()
        .map(|rule| QuotedAbilityNode { rule })
        .collect())
}
