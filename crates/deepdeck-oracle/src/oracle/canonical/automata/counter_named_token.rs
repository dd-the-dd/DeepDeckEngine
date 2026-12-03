use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CounterEffectNode, LocalEffectNode, LocalPlayerReference, NamedTokenCreationPattern,
    NamedTokenSpec, NumericAtom, NumericExpression, TargetBinding, recognize_counter_effect,
    recognize_named_token_coordination, recognize_named_token_spec, recognize_player_reference,
};
use crate::card_catalog::named_token_printing;
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};
use crate::oracle::model::RecognizedEntity;
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CreateNamedTokensEffectNode {
    pub player: LocalPlayerReference,
    pub creation: NamedTokenCreationPattern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CounterNamedTokenSequenceNode {
    pub counter: CounterEffectNode,
    pub token_creation: CreateNamedTokensEffectNode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NamedTokenCreationState {
    Player,
    Action,
    Complete,
}

pub(super) fn recognize_named_token_identity(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<String> {
    cursor.enter("token.named.catalog-identity");
    let mut parts = Vec::new();
    while cursor
        .peek_token()
        .is_some_and(|token| token.token_type == "namedTokenWord")
    {
        parts.push(cursor.consume_type("namedTokenWord")?.raw.clone());
    }
    cursor.require(!parts.is_empty(), "an exact catalog-backed named token")?;
    let name = parts.join(" ");
    cursor.require(
        named_token_printing(&name).ok().flatten().is_some(),
        "an exact catalog-backed named token",
    )?;
    Ok(name)
}

/// Recognizes `[<player>] create(s) <quantity> <named artifact> token(s)` while
/// resolving controller anaphora through the parent's target binding. An
/// omitted subject is the ability controller, as in ordinary imperative
/// spell and triggered-ability instructions.
pub(in crate::oracle::canonical) fn recognize_create_named_tokens_effect(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
) -> MachineResult<CreateNamedTokensEffectNode> {
    let mut state = NamedTokenCreationState::Player;
    let mut player = None;
    let mut creation = None;
    loop {
        state = match state {
            NamedTokenCreationState::Player => {
                cursor.enter("effect.create-named-token.player");
                player = Some(
                    if crate::oracle::canonical::automata::lemma_at(
                        &cursor,
                        VerbLemma::Create,
                        crate::oracle::canonical::automata::VerbAgreement::Base,
                    ) {
                        LocalPlayerReference::Controller
                    } else {
                        recognize_player_reference(cursor, antecedent)?
                    },
                );
                NamedTokenCreationState::Action
            }
            NamedTokenCreationState::Action => {
                cursor.enter("effect.create-named-token.action");
                let action = cursor.consume_type("actionWord")?;
                let player = player
                    .as_ref()
                    .ok_or_else(|| cursor.fail("a populated token controller"))?;
                match player {
                    LocalPlayerReference::Controller => cursor.require(
                        is_verb_form(&action.raw, VerbLemma::Create, VerbForm::Base),
                        "the second-person `create` token action",
                    )?,
                    LocalPlayerReference::ControllerOf(_)
                    | LocalPlayerReference::ControllerOfQualified(_)
                    | LocalPlayerReference::Bound(_) => cursor.require(
                        is_verb_form(
                            &action.raw,
                            VerbLemma::Create,
                            VerbForm::ThirdPersonSingular,
                        ),
                        "the third-person `creates` token action",
                    )?,
                }
                creation = Some(recognize_named_token_spec(cursor)?);
                NamedTokenCreationState::Complete
            }
            NamedTokenCreationState::Complete => {
                cursor.enter("effect.create-named-token.complete");
                let first = cursor.require_value(creation, "a named-token specification")?;
                let creation = recognize_named_token_coordination(cursor, first)?;
                return Ok(CreateNamedTokensEffectNode {
                    player: cursor.require_value(player, "a named-token controller")?,
                    creation,
                });
            }
        };
    }
}

thread_local! {
    static REMINDER_COMPILATION_STACK: RefCell<BTreeSet<String>> = RefCell::new(BTreeSet::new());
}

struct ReminderCompilationGuard(String);

impl ReminderCompilationGuard {
    fn enter(name: &str) -> Option<Self> {
        let key = name.trim().to_ascii_lowercase();
        REMINDER_COMPILATION_STACK
            .with(|stack| stack.borrow_mut().insert(key.clone()).then_some(Self(key)))
    }
}

impl Drop for ReminderCompilationGuard {
    fn drop(&mut self) {
        REMINDER_COMPILATION_STACK.with(|stack| {
            stack.borrow_mut().remove(&self.0);
        });
    }
}

/// Validates a named-token reminder as a semantic projection of the catalog
/// definition. Both the embedded Oracle and the catalog Oracle are compiled by
/// the shared ability grammar (the token spec's quoted-ability slot), so
/// equivalent grammar compares equal as primitive IR without sentence
/// matching. The card effect still stores only the token identity.
pub(in crate::oracle::canonical) fn recognize_named_token_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: &NumericAtom,
    token_name: &str,
) -> MachineResult<()> {
    cursor.enter("reminder.named-token.open");
    cursor.consume("(")?;
    cursor.enter("reminder.named-token.subject");
    // A computed count (`a Food token for each creature you control`, `X
    // Treasure tokens`) is restated in either number: Oracle writes both
    // `It's an artifact ...` and `They're artifacts ...` after it.
    let singular = matches!(quantity, NumericAtom::Integer(1))
        || (matches!(quantity, NumericAtom::VariableX)
            && cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("it's")));
    if singular {
        cursor.consume("it's")?;
        if cursor
            .peek()
            .is_some_and(|raw| matches!(raw.to_ascii_lowercase().as_str(), "a" | "an"))
        {
            cursor.advance_to(cursor.position() + 1)?;
        }
    } else {
        cursor.consume("they're")?;
    }

    recognize_named_token_reminder_body(
        cursor,
        token_name,
        NamedTokenReminderBoundary::FinalParenthesis,
    )
}

enum NamedTokenReminderBoundary {
    FinalParenthesis,
    NextDescription,
}

/// Whether `raw` closes a reminder description: its sentence period or the
/// reminder's own closing parenthesis.
fn reminder_description_ends(raw: &str) -> bool {
    raw == "." || raw == ")"
}

/// The printed line of one quoted ability of a reminder list (CR 113.1):
/// Oracle punctuates the list inside the quotation marks (`"{T}: Add {C}"
/// and "..."`, `"... with haste," and "..."`), so the comma that separates
/// the items is not part of the ability and an item without its final
/// period is still a complete sentence of the token's printed text.
fn quoted_ability_line(tokens: &[RecognizedEntity]) -> String {
    let body = match tokens.split_last() {
        Some((last, body)) if last.raw == "," => body,
        _ => tokens,
    };
    let mut line = source_text(body);
    if body.last().is_some_and(|token| token.raw != ".") {
        line.push('.');
    }
    line
}

/// `{2}{R}` and `2/2` written in a reminder description: the token's printed
/// mana cost and power/toughness (CR 111.4 lists both among the
/// characteristics an effect may define), which must be exactly the catalog
/// token's. `None` when the word is neither.
fn reminder_printed_characteristic(raw: &str) -> Option<PrintedReminderCharacteristic> {
    if raw.starts_with('{') && raw.ends_with('}') {
        return Some(PrintedReminderCharacteristic::ManaCost);
    }
    let (power, toughness) = raw.split_once('/')?;
    let statistic = |value: &str| {
        !value.is_empty()
            && value
                .chars()
                .all(|character| character.is_ascii_digit() || "*+-".contains(character))
    };
    (statistic(power) && statistic(toughness)).then_some(PrintedReminderCharacteristic::Statistics)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrintedReminderCharacteristic {
    ManaCost,
    Statistics,
}

fn recognize_named_token_reminder_body(
    cursor: &mut OracleTokenCursor<'_>,
    token_name: &str,
    boundary: NamedTokenReminderBoundary,
) -> MachineResult<()> {
    cursor.enter("reminder.named-token.semantic-match");
    cursor.enter("reminder.named-token.semantic-match");
    let descriptor_start = cursor.position();
    while cursor
        .peek()
        .is_some_and(|raw| !raw.eq_ignore_ascii_case("with") && !reminder_description_ends(raw))
    {
        cursor.advance_to(cursor.position() + 1)?;
    }
    let descriptor_end = cursor.position();
    cursor.require(
        descriptor_end > descriptor_start,
        "a token type description",
    )?;
    cursor.consume("with")?;
    // `with indestructible and "..."`: keyword abilities listed before the
    // quoted ones are lines of the same printed Oracle text (CR 111.4).
    // `with flying.`: a keyword list alone states every ability.
    cursor.enter("reminder.named-token.keyword-lines");
    let keyword_start = cursor.position();
    while cursor
        .peek()
        .is_some_and(|raw| raw != "\"" && !reminder_description_ends(raw))
    {
        cursor.advance_to(cursor.position() + 1)?;
    }
    let quoted_follows = cursor.peek() == Some("\"");
    let keyword_lines = keyword_reminder_lines(
        cursor.token_slice(keyword_start, cursor.position()),
        quoted_follows,
    );
    cursor.require(
        keyword_lines.is_some(),
        "keyword abilities joined by `,` and `and`, closed by `,` or `and` before the quoted abilities",
    )?;
    let mut lines = keyword_lines.unwrap_or_default();
    if quoted_follows {
        // `"A"`, `"A" and "B"`, `"A," "B," and "C."`: each quoted ability is
        // one printed line; the list separators belong to the reminder.
        cursor.enter("reminder.named-token.quoted-abilities");
        loop {
            cursor.consume("\"")?;
            let oracle_start = cursor.position();
            while cursor.peek().is_some_and(|raw| raw != "\"") {
                cursor.advance_to(cursor.position() + 1)?;
            }
            let oracle_end = cursor.position();
            cursor.require(oracle_end > oracle_start, "embedded token Oracle")?;
            lines.push(quoted_ability_line(
                cursor.token_slice(oracle_start, oracle_end),
            ));
            cursor.consume("\"")?;
            let mut next = cursor.clone();
            if next.peek() == Some(",") {
                next.consume(",")?;
            }
            if next
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            {
                next.consume("and")?;
            }
            if next.peek() != Some("\"") {
                break;
            }
            *cursor = next;
        }
    }
    cursor.enter("reminder.named-token.semantic-match");
    cursor.require(!lines.is_empty(), "embedded token Oracle")?;
    if matches!(boundary, NamedTokenReminderBoundary::FinalParenthesis) {
        // `with flying.)`: the keyword list closes its own sentence.
        if !quoted_follows && cursor.peek() == Some(".") {
            cursor.consume(".")?;
        }
        cursor.consume(")")?;
    }

    cursor.enter("reminder.named-token.semantic-match");
    let Some(_guard) = ReminderCompilationGuard::enter(token_name) else {
        return Err(cursor.fail("an acyclic named-token reminder reference"));
    };
    let printing = named_token_printing(token_name)
        .ok()
        .flatten()
        .ok_or_else(|| cursor.fail("a catalog-backed named-token definition"))?;
    let type_line = printing
        .type_line
        .as_deref()
        .ok_or_else(|| cursor.fail("a catalog token type line"))?;
    let type_words = type_line
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.trim_end_matches('s').to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let catalog_colors = printing.color_names();
    let descriptors = cursor.token_slice(descriptor_start, descriptor_end);
    let mut described_colors = BTreeSet::new();
    let mut described_colorless = false;
    let mut descriptors_compatible = true;
    let mut described_mana_cost = String::new();
    let mut described_statistics = None;
    for token in descriptors {
        let raw = token.raw.to_ascii_lowercase();
        if let Some(characteristic) = reminder_printed_characteristic(&token.raw) {
            match characteristic {
                PrintedReminderCharacteristic::ManaCost => {
                    described_mana_cost.push_str(&token.raw);
                }
                PrintedReminderCharacteristic::Statistics => {
                    descriptors_compatible &= described_statistics.is_none();
                    described_statistics = Some(token.raw.clone());
                }
            }
        } else if raw == "colorless" {
            described_colorless = true;
        } else if let Some(color) = catalog_colors.iter().find(|color| **color == raw) {
            described_colors.insert(*color);
        } else if raw == "and" && !catalog_colors.is_empty() {
        } else {
            descriptors_compatible &= type_words.contains(raw.trim_end_matches('s'));
        }
    }
    // A colored token must be described by exactly its printed colors; a
    // colorless description is valid only for a token without colors.
    descriptors_compatible &= described_colors.len() == catalog_colors.len()
        && (!described_colorless || catalog_colors.is_empty());
    // A written mana cost or power/toughness restates the catalog token's
    // printed one exactly (`It's a {2}{R} 2/2 Weird creature ...`).
    descriptors_compatible &= described_mana_cost.is_empty()
        || printing.mana_cost.as_deref() == Some(described_mana_cost.as_str());
    descriptors_compatible &= described_statistics.as_deref().is_none_or(|statistics| {
        printing
            .power
            .as_deref()
            .zip(printing.toughness.as_deref())
            .is_some_and(|(power, toughness)| statistics == format!("{power}/{toughness}"))
    });
    cursor.require(
        descriptors_compatible,
        "a reminder type description compatible with the catalog token",
    )?;
    let catalog_oracle = printing
        .oracle_text
        .as_deref()
        .ok_or_else(|| cursor.fail("catalog token Oracle"))?;
    let embedded_oracle = lines.join("\n");
    let embedded_rules =
        compile_token_rules_with_shared_grammar(token_name, type_line, &embedded_oracle);
    let matches = embedded_rules.is_some()
        && embedded_rules
            == compile_token_rules_with_shared_grammar(token_name, type_line, catalog_oracle);
    cursor.require(matches, "the catalog token type line and canonical rules")
}

/// The keyword abilities a reminder lists, as printed Oracle lines
/// (`indestructible and` -> `Indestructible`). Before quoted abilities the
/// list is closed by `and` or `,` (`with haste, "..."`); alone it ends with
/// its last keyword (`with flying and haste`). Empty when the quote follows
/// `with` directly; `None` when the words are not such a `,`/`and` list.
fn keyword_reminder_lines(
    tokens: &[RecognizedEntity],
    quoted_follows: bool,
) -> Option<Vec<String>> {
    if tokens.is_empty() {
        return quoted_follows.then(Vec::new);
    }
    let items = if quoted_follows {
        let (last, items) = tokens.split_last()?;
        if !(last.raw.eq_ignore_ascii_case("and") || last.raw == ",") {
            return None;
        }
        items
    } else {
        let last = tokens.last()?;
        if last.raw == "," || last.raw.eq_ignore_ascii_case("and") {
            return None;
        }
        tokens
    };
    let mut lines = Vec::new();
    for item in items.split(|token| token.raw == "," || token.raw.eq_ignore_ascii_case("and")) {
        if item.is_empty() {
            continue;
        }
        let text = source_text(item);
        let mut characters = text.chars();
        let first = characters.next()?;
        lines.push(first.to_uppercase().chain(characters).collect());
    }
    (!lines.is_empty()).then_some(lines)
}

/// Rebuilds source text from token spans; gaps become single spaces.
pub(in crate::oracle::canonical) fn source_text(tokens: &[RecognizedEntity]) -> String {
    let mut text = String::new();
    let mut previous_end = None;
    for token in tokens {
        if previous_end.is_some_and(|end| end < token.span_start) {
            text.push(' ');
        }
        text.push_str(&token.raw);
        previous_end = Some(token.span_end);
    }
    text
}

/// Compiles token Oracle text as an ordinary card face. Every ability must be
/// canonical; a partially parsed token has no definition.
fn compile_token_rules_with_shared_grammar(
    token_name: &str,
    type_line: &str,
    oracle: &str,
) -> Option<Vec<serde_json::Value>> {
    let result = crate::oracle::parse_oracle_card(crate::oracle::OracleCardParseRequest {
        card_name: token_name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle.to_string()),
        layout: Some("token".to_string()),
        faces: Vec::new(),
    });
    let rules = result
        .abilities
        .iter()
        .map(|ability| {
            (ability.status == "canonical")
                .then(|| ability.rule.clone())
                .flatten()
        })
        .collect::<Option<Vec<_>>>()?;
    (!rules.is_empty()).then_some(rules)
}

/// Executable rules of a built-in catalog token: its Oracle text compiled by
/// the shared ability grammar, so no per-token compiler or closed token
/// vocabulary exists.
pub(in crate::oracle::canonical) fn compile_named_token_catalog_rules(
    token_name: &str,
    type_line: &str,
    oracle: &str,
) -> Option<Vec<serde_json::Value>> {
    compile_token_rules_with_shared_grammar(token_name, type_line, oracle)
}

/// The catalog identities a reminder after this action restates: a catalog
/// creation, or a predefined identity read as the shared creation body.
pub(in crate::oracle::canonical) fn reminded_token_creation(
    effect: &LocalEffectNode,
) -> Option<NamedTokenCreationPattern> {
    match effect {
        LocalEffectNode::CreateNamedTokens(creation) => Some(creation.creation.clone()),
        LocalEffectNode::CreateExplicitTokens(node) if node.additional.is_empty() => {
            predefined_creation(&node.body)
        }
        LocalEffectNode::PlayerAction(action) => match &action.action {
            super::SingularPlayerAction::CreateTokens(body) => predefined_creation(body),
            _ => None,
        },
        _ => None,
    }
}

/// The catalog identity of a shared creation body, as the reminder reads it.
fn predefined_creation(body: &super::TokenCreationBodyNode) -> Option<NamedTokenCreationPattern> {
    let token_name = body.predefined()?.to_string();
    // The reminder only reads the grammatical number.
    let quantity = match body.quantity {
        NumericExpression::Atom(NumericAtom::Integer(1)) => NumericAtom::Integer(1),
        _ => NumericAtom::VariableX,
    };
    Some(NamedTokenCreationPattern::Single(NamedTokenSpec {
        quantity,
        token_name,
        tapped: body.tapped,
    }))
}

/// The reminder after a catalog creation: a Role restates its own rules and
/// the Role uniqueness rule (CR 303.7); other identities are described as
/// `It's a ... with "..."`.
pub(in crate::oracle::canonical) fn recognize_token_creation_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    creation: &NamedTokenCreationPattern,
) -> MachineResult<()> {
    if let NamedTokenCreationPattern::Single(spec) = creation
        && named_token_printing(&spec.token_name)
            .ok()
            .flatten()
            .and_then(|printing| printing.type_line.as_deref())
            .is_some_and(|type_line| {
                type_line
                    .split(|character: char| !character.is_alphanumeric())
                    .any(|word| word == "Role")
            })
    {
        return recognize_role_reminder(cursor, &spec.token_name);
    }
    recognize_named_token_creation_reminder(cursor, creation)
}

const ROLE_UNIQUENESS_REMINDER: [&str; 15] = [
    "if",
    "you",
    "control",
    "another",
    "role",
    "on",
    "it",
    ",",
    "put",
    "that",
    "one",
    "into",
    "the",
    "graveyard",
    ".",
];

const LATER_ROLE_UNIQUENESS_REMINDER: [&str; 17] = [
    "if",
    "you",
    "put",
    "another",
    "role",
    "on",
    "the",
    "creature",
    "later",
    ",",
    "put",
    "this",
    "one",
    "into",
    "the",
    "graveyard",
    ".",
];

/// `(If you control another Role on it, put that one into the graveyard.
/// RULES)`: the restated Role uniqueness rule (CR 303.7a, before or after
/// the rules) and the Role's own rules, compiled by the shared grammar and
/// compared with the catalog rules other than its `Enchant` keyword.
fn recognize_role_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    token_name: &str,
) -> MachineResult<()> {
    cursor.enter("reminder.role.open");
    cursor.consume("(")?;
    let phrase_at = |cursor: &OracleTokenCursor<'_>, position: usize, phrase: &[&str]| {
        let tokens = cursor.token_slice(position, position + phrase.len());
        tokens.len() == phrase.len()
            && tokens
                .iter()
                .zip(phrase)
                .all(|(token, word)| token.raw.eq_ignore_ascii_case(word))
    };
    if phrase_at(cursor, cursor.position(), &ROLE_UNIQUENESS_REMINDER) {
        cursor.enter("reminder.role.uniqueness");
        cursor.consume_phrase(&ROLE_UNIQUENESS_REMINDER)?;
    }
    cursor.enter("reminder.role.rules");
    let rules_start = cursor.position();
    let mut quoted = false;
    let mut close = rules_start;
    while let Some(token) = cursor.token_slice(close, close + 1).first() {
        if token.raw == "\"" {
            quoted = !quoted;
        } else if token.raw == ")" && !quoted {
            break;
        }
        close += 1;
    }
    let trailing = close >= rules_start + LATER_ROLE_UNIQUENESS_REMINDER.len()
        && phrase_at(
            cursor,
            close - LATER_ROLE_UNIQUENESS_REMINDER.len(),
            &LATER_ROLE_UNIQUENESS_REMINDER,
        );
    let rules_end = if trailing {
        close - LATER_ROLE_UNIQUENESS_REMINDER.len()
    } else {
        close
    };
    cursor.require(rules_end > rules_start, "the restated rules of the Role")?;
    let embedded = source_text(cursor.token_slice(rules_start, rules_end));
    // A reminder restates the Role's paragraphs as one run of sentences
    // (`Enchanted creature gets +1/+1. When this token is put into a
    // graveyard, ...`): each written sentence outside quotes is also read
    // as its own paragraph, as the catalog printing breaks them.
    let embedded_paragraphs = {
        let mut paragraphs = Vec::new();
        let mut start = rules_start;
        let mut quoted = false;
        for position in rules_start..rules_end {
            let raw = &cursor.token_slice(position, position + 1)[0].raw;
            if raw == "\"" {
                quoted = !quoted;
            } else if raw == "." && !quoted {
                paragraphs.push(source_text(cursor.token_slice(start, position + 1)));
                start = position + 1;
            }
        }
        if start < rules_end {
            paragraphs.push(source_text(cursor.token_slice(start, rules_end)));
        }
        paragraphs.join(
            "
",
        )
    };
    cursor.advance_to(rules_end)?;
    if trailing {
        cursor.enter("reminder.role.uniqueness");
        cursor.consume_phrase(&LATER_ROLE_UNIQUENESS_REMINDER)?;
    }
    cursor.enter("reminder.role.close");
    cursor.consume(")")?;
    cursor.enter("reminder.role.semantic-match");
    let Some(_guard) = ReminderCompilationGuard::enter(token_name) else {
        return Err(cursor.fail("an acyclic named-token reminder reference"));
    };
    let printing = named_token_printing(token_name)
        .ok()
        .flatten()
        .ok_or_else(|| cursor.fail("a catalog-backed Role definition"))?;
    let type_line = printing
        .type_line
        .as_deref()
        .ok_or_else(|| cursor.fail("a catalog Role type line"))?;
    let catalog_oracle = printing
        .oracle_text
        .as_deref()
        .ok_or_else(|| cursor.fail("catalog Role Oracle"))?;
    let catalog_rules =
        compile_token_rules_with_shared_grammar(token_name, type_line, catalog_oracle).map(
            |rules| {
                rules
                    .into_iter()
                    .filter(|rule| {
                        !(rule["kind"] == "keywordAbility" && rule["ability"]["kind"] == "enchant")
                    })
                    .collect::<Vec<_>>()
            },
        );
    let matches_catalog = |text: &str| {
        let rules = compile_token_rules_with_shared_grammar(token_name, type_line, text);
        rules.is_some() && rules == catalog_rules
    };
    cursor.require(
        matches_catalog(&embedded) || matches_catalog(&embedded_paragraphs),
        "the catalog Role rules other than its Enchant keyword",
    )
}

pub(in crate::oracle::canonical) fn recognize_named_token_creation_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    creation: &NamedTokenCreationPattern,
) -> MachineResult<()> {
    let specs = match creation {
        NamedTokenCreationPattern::Single(spec) => {
            return recognize_named_token_reminder(cursor, &spec.quantity, &spec.token_name);
        }
        NamedTokenCreationPattern::OneOf(specs) => specs,
    };
    cursor.enter("reminder.named-token-list.open");
    cursor.consume("(")?;
    let expected = specs
        .iter()
        .map(|s| s.token_name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    while cursor.peek().is_some_and(|s| s != ")") {
        cursor.enter("reminder.named-token-list.subject");
        let article = cursor
            .peek()
            .is_some_and(|s| s.eq_ignore_ascii_case("a") || s.eq_ignore_ascii_case("an"));
        if article {
            cursor.advance_to(cursor.position() + 1)?;
        }
        let name = recognize_named_token_identity(cursor)?;
        let key = name.to_ascii_lowercase();
        cursor.require(
            expected.contains(&key) && seen.insert(key),
            "one description per selected catalog token identity",
        )?;
        if article {
            cursor.consume("token")?;
        }
        cursor.consume("is")?;
        if cursor
            .peek()
            .is_some_and(|s| s.eq_ignore_ascii_case("a") || s.eq_ignore_ascii_case("an"))
        {
            cursor.advance_to(cursor.position() + 1)?;
        }
        recognize_named_token_reminder_body(
            cursor,
            &name,
            NamedTokenReminderBoundary::NextDescription,
        )?;
        if cursor.peek() == Some(".") {
            cursor.consume(".")?;
        }
    }
    cursor.enter("reminder.named-token-list.coverage");
    cursor.require(
        seen == expected,
        "descriptions for every alternative token identity",
    )?;
    cursor.consume(")")?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CounterNamedTokenState {
    Counter,
    SentenceBoundary,
    TokenCreation,
    TokenTerminator,
    ReminderOrComplete,
    Complete,
}

/// Composes a counter effect with an independently recognized named-token
/// creation linked to the countered object's controller.
pub(in crate::oracle::canonical) fn recognize_counter_named_token_sequence(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterNamedTokenSequenceNode> {
    let mut state = CounterNamedTokenState::Counter;
    let mut counter = None;
    let mut token_creation = None;
    loop {
        state = match state {
            CounterNamedTokenState::Counter => {
                cursor.enter("sequence.counter-named-token.counter");
                let parsed = recognize_counter_effect(cursor)?;
                let LocalEffectNode::CounterSpell(effect) = parsed else {
                    return Err(cursor.fail("a counter-spell effect"));
                };
                counter = Some(effect);
                CounterNamedTokenState::SentenceBoundary
            }
            CounterNamedTokenState::SentenceBoundary => {
                cursor.enter("sequence.counter-named-token.sentence-boundary");
                cursor.consume(".")?;
                CounterNamedTokenState::TokenCreation
            }
            CounterNamedTokenState::TokenCreation => {
                cursor.enter("sequence.counter-named-token.creation");
                token_creation = Some(recognize_create_named_tokens_effect(
                    cursor,
                    Some(TargetBinding {
                        effect_index: 0,
                        slot_index: 0,
                    }),
                )?);
                CounterNamedTokenState::TokenTerminator
            }
            CounterNamedTokenState::TokenTerminator => {
                cursor.enter("sequence.counter-named-token.creation-terminator");
                cursor.consume(".")?;
                CounterNamedTokenState::ReminderOrComplete
            }
            CounterNamedTokenState::ReminderOrComplete => {
                cursor.enter("sequence.counter-named-token.reminder-or-complete");
                if cursor.peek().is_some_and(|raw| raw == "(") {
                    let creation = token_creation
                        .as_ref()
                        .ok_or_else(|| cursor.fail("a completed named-token creation"))?;
                    recognize_named_token_creation_reminder(cursor, &creation.creation)?;
                }
                CounterNamedTokenState::Complete
            }
            CounterNamedTokenState::Complete => {
                cursor.enter("sequence.counter-named-token.complete");
                cursor.finish()?;
                return Ok(CounterNamedTokenSequenceNode {
                    counter: cursor.require_value(counter, "a counter effect")?,
                    token_creation: cursor
                        .require_value(token_creation, "a linked named-token creation")?,
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "counter_named_token_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "named_token_catalog_tests.rs"]
mod catalog_tests;
