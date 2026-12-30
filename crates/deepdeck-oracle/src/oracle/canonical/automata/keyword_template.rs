//! Keyword abilities defined by a versioned rules template (CR 702).
//!
//! A template keyword is one data row of `keyword-templates-v1.json`: its
//! lexeme, the kind of its printed parameter, the CR clause that defines it,
//! and that definition written as ordinary Oracle rules text with parameter
//! placeholders. This child only reads the keyword line: the lexeme, the
//! parameter (with the shared numeric and mana-cost children) and an optional
//! reminder, validated against the row's reminder renderings. It then returns
//! the definition instantiated with the printed parameter; compiling that
//! text belongs to the ordinary ability parser (see
//! `abilities/keyword_template_expansion.rs`).
//!
//! ```text
//! Line      := LEXEME Parameter [ "(" Reminder ")" ]
//! Parameter := ε | N | MANA-COST | N "—" MANA-COST
//!            | "—" COST-SEQUENCE [ "." ]       (cost keywords; see below)
//!            | "X" "," WhereX [ "." ]          (count keywords only)
//! WhereX    := "where" "X" "is" NUMERIC-DEFINITION
//! ```
//!
//! A cost keyword whose definition pays `[cost]` as activation costs (the
//! `$cost` placeholder is followed by `:` or `,`, as in `[Cost], Exile this
//! card from your graveyard: ...`) may print a nonmana cost after an em
//! dash (`Eternalize—{2}{W}{W}, Discard a card.`, CR 702.1). That cost is
//! read by the shared activation-cost sequence, so an unsupported cost
//! fails at its own cost item; the printed text then instantiates `$cost`
//! like a printed mana cost. A definition paying `[cost]` inside a sentence
//! (`you may pay [cost]`) takes no cost sequence and fails at the dash.
//!
//! A variable count (CR 107.3) instantiates the definition with the symbol
//! `X` and attaches the printed `where X is ...` definition to the first
//! sentence of each ability that uses X, so the ordinary ability parser binds
//! X with the shared where-X numeric grammar. A variable count without its
//! definition, or with a placeholder that needs a literal multiple, fails.
//!
//! Placeholders in a definition or reminder:
//!
//! ```text
//! $N                 the printed count, in digits        (+$N/+$N, loses $N life)
//! $Nw                the printed count as a number word  (two)
//! $N{ONE|MANY}       ONE when the count is 1, MANY otherwise (number agreement)
//! $Nrepeat[TEXT]     TEXT written N times               ({R}{R}; CR form `N TEXT`)
//! $Ntimes[TEXT]      TEXT, `twice TEXT`, `three times TEXT`, ... (a multiple)
//! $cost              the printed mana cost, as printed
//! $subtypes          the face's subtypes, in printed order      (reminders only)
//! $subtypeAlternatives  the face's subtypes joined by `and/or`  (reminders only)
//! $threshold         a printed band threshold, captured from the reminder
//!                    (reminders only; see `thresholdBand`)
//! $phyrexian         a printed Phyrexian mana symbol, captured from the
//!                    reminder (reminders only)                ({G/U/P})
//! $phyrexianAlternatives  the colored payments of that symbol, joined as an
//!                    Oracle alternative before `2 life` ({G}, {U}, or)
//! ```
//!
//! A reminder may restate a definition with the card's own subtypes (Embalm's
//! `a white Zombie Human Warrior`, Amplify's `each Bird and/or Soldier card`):
//! those placeholders read the face type line and never occur in a
//! definition, which quotes the CR's symbolic form.
use std::sync::OnceLock;

use serde::Deserialize;

use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::recognize_oracle_entities;

const EMBEDDED_TEMPLATES: &str =
    include_str!("../../../../../../data/ability-catalog/keyword-templates-v1.json");

pub(in crate::oracle::canonical) const KEYWORD_TEMPLATE_SCHEMA: &str =
    "deepdeck-keyword-templates/v1";

/// The kind of printed parameter a template keyword takes (CR 702.1).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordTemplateParameter {
    None,
    Count,
    ManaCost,
    /// `N—[cost]` (CR 702.77a).
    CountThenManaCost,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::oracle::canonical) struct KeywordTemplate {
    pub canonical_id: String,
    pub template_version: u32,
    pub lexeme: String,
    pub parameter: KeywordTemplateParameter,
    /// The cached CR clause (`ability-catalog-v1.json`) the abilities quote.
    pub rules_clause: String,
    pub rules_section: String,
    /// A subtype the face must carry when the definition names the source by
    /// it (`this Equipment`, CR 702.92a).
    #[serde(default)]
    pub face_subtype: Option<String>,
    /// The action the keyword's ability performs, published as an event of
    /// that lemma when it is performed as the ability resolves (exploit,
    /// CR 702.110b). `None` for a keyword that names no action.
    #[serde(default)]
    pub named_action: Option<KeywordNamedAction>,
    /// A definition the shared Oracle grammar does not write as a printed
    /// sentence: a game-state check, a player designation or an activation
    /// from a hidden zone (CR 702.1). The row then has no `abilities`; its
    /// typed expansion (`abilities/keyword_template_expansion.rs`) lowers the
    /// intrinsic rule to ordinary IR primitives.
    #[serde(default)]
    pub intrinsic: Option<KeywordIntrinsic>,
    /// The activation costs an intrinsic activated definition quotes from its
    /// CR clause (`$cost, Reveal this card from your hand, ...`), read again
    /// by the shared activation-cost sequence.
    #[serde(default)]
    pub activation_costs: Option<String>,
    /// The kind of face the definition applies to (CR 702.195a: storied is
    /// a static ability of a permanent).
    #[serde(default)]
    pub face_kind: Option<KeywordFaceKind>,
    /// The band a reminder's `$threshold` names (CR 722.2b). Oracle text
    /// omits a station card's power/toughness box; its reminder (`It's an
    /// artifact creature at 6+.`) is the only Oracle evidence of the
    /// striation that holds it, so the captured threshold becomes that
    /// band's type change.
    #[serde(default)]
    pub threshold_band: Option<KeywordThresholdBand>,
    /// Where the definition pays its `[cost]` (CR 702.1): as the activation
    /// costs of its abilities (`$cost: Return ...`, `$cost, Exile this card
    /// ...`), which is the only kind of keyword that prints a cost sequence
    /// after an em dash. `None` for a cost paid inside a sentence (`you may
    /// pay $cost`), which is a mana cost.
    #[serde(default)]
    pub cost_slot: Option<KeywordCostSlot>,
    /// One Oracle ability per ability the keyword represents.
    pub abilities: Vec<String>,
    /// Accepted reminder renderings, without their parentheses.
    pub reminders: Vec<String>,
    /// The definition of the keyword written with `X` when the rules give
    /// that variant its own meaning (`Bloodthirst X`, CR 702.54c): its
    /// abilities and reminders replace the counted ones, and its reminder
    /// states the definition of X.
    #[serde(default)]
    pub variable: Option<KeywordVariableDefinition>,
}

/// The `X` variant of a counted keyword (CR 702.54c): its own rules
/// section, abilities written with `$N` read as `X`, and the reminders that
/// restate the definition of X.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::oracle::canonical) struct KeywordVariableDefinition {
    pub rules_section: String,
    pub abilities: Vec<String>,
    pub reminders: Vec<String>,
}

/// A keyword's named action: its lemma and the engine action performing it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::oracle::canonical) struct KeywordNamedAction {
    pub lemma: String,
    pub performed_by: KeywordActionPerformer,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordActionPerformer {
    /// The ability's controller sacrifices a permanent as it resolves.
    Sacrifice,
    /// The ability resolves (CR 702.189b: a player firebends whenever a
    /// firebending ability they control resolves).
    Resolution,
}

impl KeywordActionPerformer {
    pub(in crate::oracle::canonical) fn as_str(self) -> &'static str {
        match self {
            Self::Sacrifice => "sacrifice",
            Self::Resolution => "resolution",
        }
    }
}

/// An intrinsic keyword definition (CR 702.1) and the rule it lowers to.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordIntrinsic {
    /// CR 702.131b: any time the controller controls ten or more permanents
    /// and doesn't have the city's blessing, they get it for the rest of the
    /// game (a state check of the permanent with ascend); CR 702.131a: on an
    /// instant or sorcery, the same check is a spell ability.
    Ascend,
    /// CR 702.195a: the same state check for an enduring story over three or
    /// more artifacts, Sagas and/or legendary permanents.
    Storied,
    /// CR 702.155a-b: the Saga's entry chapter choice and its chapter
    /// trigger restriction.
    ReadAhead,
    /// CR 702.179a: a player who controls a permanent with start your
    /// engines! and has no speed gets speed 1 (a state-based action).
    StartYourEngines,
    /// CR 702.49a, 702.49c: an activated ability functioning only in hand
    /// whose effect puts this card onto the battlefield tapped and attacking
    /// what the returned attacker was attacking.
    Ninjutsu,
    /// CR 702.49d: ninjutsu that also functions while the card is in the
    /// command zone: the same activated ability from each of the two zones.
    CommanderNinjutsu,
    /// CR 702.26a: a rule of the untap step: the phased-in permanents with
    /// phasing the active player controls phase out (with their attached
    /// permanents, CR 702.26g) as that player's phased-out ones phase in.
    Phasing,
    /// CR 702.150a: a planeswalker cast with life paid for Phyrexian mana
    /// symbols of its cost enters with two fewer loyalty counters for each
    /// of those symbols.
    Compleated,
    /// CR 702.145b: a front face that enters transformed at night, transforms
    /// as it becomes night and transforms only by this ability; CR 702.145d:
    /// while it is neither day nor night, controlling it makes it day. The
    /// game's day/night designation and its untap-step change (CR 502.2) are
    /// engine rules that read the keyword.
    Daybound,
    /// CR 702.145e: the back face that transforms as it becomes day and only
    /// by this ability; CR 702.145g: while it is neither day nor night and no
    /// permanent has daybound, controlling it makes it night.
    Nightbound,
    /// CR 702.154a-b: an optional cost to attack (tapping a creature that
    /// isn't attacking) and the triggered ability linked to it, which adds
    /// that creature's power to this one's.
    Enlist,
    /// CR 702.104a: as the creature enters, a chosen opponent may put N
    /// additional +1/+1 counters on it; the permanent keeps whether they did
    /// (CR 702.104b). The runtime keyword carries N.
    Tribute,
}

impl KeywordIntrinsic {
    /// The runtime keyword kind of a keyword-ability intrinsic, or `None`
    /// for an intrinsic lowered to its own typed rule.
    pub(in crate::oracle::canonical) fn keyword_kind(self) -> Option<&'static str> {
        match self {
            Self::Ascend => Some("ascend"),
            Self::Storied => Some("storied"),
            Self::ReadAhead => Some("readAhead"),
            Self::StartYourEngines => Some("startYourEngines"),
            Self::Phasing => Some("phasing"),
            Self::Compleated => Some("compleated"),
            Self::Daybound => Some("daybound"),
            Self::Nightbound => Some("nightbound"),
            Self::Ninjutsu | Self::CommanderNinjutsu | Self::Enlist | Self::Tribute => None,
        }
    }
}

/// The rule a reminder-captured band threshold stands for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordThresholdBand {
    /// CR 722.2b: as long as the permanent has N or more charge counters on
    /// it, it is a creature in addition to its other types, with the base
    /// power and toughness of its (only) power/toughness box.
    StationCreature,
}

/// Where a keyword definition pays its printed `[cost]`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordCostSlot {
    /// The activation costs of the definition's activated abilities.
    ActivationCosts,
}

/// The face kind a keyword definition requires.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::oracle::canonical) enum KeywordFaceKind {
    /// A face with a permanent card type (CR 110.4).
    Permanent,
    /// A planeswalker face (CR 306): a definition about its loyalty.
    Planeswalker,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::oracle::canonical) struct KeywordTemplateDocument {
    pub schema_version: String,
    pub catalog_version: String,
    pub rules_effective_date: String,
    pub templates: Vec<KeywordTemplate>,
}

struct LoadedTemplate {
    template: KeywordTemplate,
    lexeme: Vec<String>,
}

struct LoadedTemplates {
    document: KeywordTemplateDocument,
    templates: Vec<LoadedTemplate>,
}

fn loaded() -> &'static LoadedTemplates {
    static TEMPLATES: OnceLock<LoadedTemplates> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let document: KeywordTemplateDocument = serde_json::from_str(EMBEDDED_TEMPLATES)
            .expect("embedded keyword templates must be valid JSON");
        assert_eq!(document.schema_version, KEYWORD_TEMPLATE_SCHEMA);
        let mut templates = document
            .templates
            .iter()
            .map(|template| LoadedTemplate {
                template: template.clone(),
                lexeme: recognize_oracle_entities(&template.lexeme)
                    .into_iter()
                    .map(|token| token.raw.to_ascii_lowercase())
                    .collect(),
            })
            .collect::<Vec<_>>();
        // Longest lexeme first, so a multiword keyword is never shadowed.
        templates.sort_by(|left, right| right.lexeme.len().cmp(&left.lexeme.len()));
        LoadedTemplates {
            document,
            templates,
        }
    })
}

pub(in crate::oracle::canonical) fn keyword_template_document() -> &'static KeywordTemplateDocument
{
    &loaded().document
}

/// The printed parameter of one keyword line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct KeywordTemplateArguments {
    pub count: Option<i64>,
    /// The printed mana cost, exactly as printed.
    pub cost: Option<String>,
    /// The subtypes of the face's type line, in printed order.
    pub subtypes: Vec<String>,
    /// A band threshold the printed reminder names (`$threshold`).
    pub threshold: Option<i64>,
    /// A Phyrexian mana symbol the printed reminder names (`$phyrexian`).
    pub phyrexian: Option<String>,
}

/// The subtypes after the type line's dash (CR 205.3a), in printed order.
fn face_subtypes(face_type_line: &str) -> Vec<String> {
    face_type_line
        .split_once('\u{2014}')
        .or_else(|| face_type_line.split_once(" - "))
        .map(|(_, subtypes)| subtypes.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

/// One keyword line read against its template, with the definition already
/// instantiated with the printed parameter.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct KeywordTemplateInvocation {
    pub template: &'static KeywordTemplate,
    pub arguments: KeywordTemplateArguments,
    pub reminder: bool,
    pub abilities: Vec<String>,
    /// The intrinsic definition's activation costs, instantiated.
    pub activation_costs: Option<String>,
    /// The printed `where X is ...` definition of a variable count, without
    /// its leading comma or final period.
    pub variable_count: Option<String>,
    pub trace: String,
}

impl KeywordTemplateInvocation {
    /// The CR section the instantiated definition quotes: the X variant's
    /// own section when the line read that variant (CR 702.54c).
    pub(in crate::oracle::canonical) fn rules_section(&self) -> &str {
        match (&self.template.variable, &self.variable_count) {
            (Some(variable), Some(_)) => &variable.rules_section,
            _ => &self.template.rules_section,
        }
    }
}

fn is_numeral(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("x") || (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()))
}

fn parameter_starts(kind: KeywordTemplateParameter, next: Option<&RecognizedEntity>) -> bool {
    match kind {
        KeywordTemplateParameter::None => next.is_none_or(|token| token.raw == "("),
        KeywordTemplateParameter::Count | KeywordTemplateParameter::CountThenManaCost => {
            next.is_some_and(|token| is_numeral(&token.raw))
        }
        KeywordTemplateParameter::ManaCost => {
            next.is_some_and(|token| token.token_type == "manaSymbol")
        }
    }
}

/// Whether the definition pays its `[cost]` as activation costs: the
/// row's typed cost slot (`costSlot`), checked against the definition's
/// `$cost` placeholders when the catalog is tested.
fn pays_cost_as_activation_costs(template: &KeywordTemplate) -> bool {
    template.parameter == KeywordTemplateParameter::ManaCost
        && template.cost_slot == Some(KeywordCostSlot::ActivationCosts)
}

/// `—` after the lexeme of a cost keyword (CR 702.1): its cost is written
/// as a cost sequence instead of a mana cost.
fn dash_cost_starts(template: &KeywordTemplate, next: Option<&RecognizedEntity>) -> bool {
    template.parameter == KeywordTemplateParameter::ManaCost
        && next.is_some_and(|token| token.raw == "\u{2014}")
}

/// Structural claim: the ability starts with a template keyword's lexeme
/// immediately followed by the start of its parameter kind (or the em dash
/// of a cost keyword's cost sequence).
fn claimed_template(tokens: &[RecognizedEntity]) -> Option<&'static LoadedTemplate> {
    loaded().templates.iter().find(|loaded| {
        let next = tokens.get(loaded.lexeme.len());
        tokens.len() >= loaded.lexeme.len()
            && loaded
                .lexeme
                .iter()
                .zip(tokens)
                .all(|(word, token)| token.raw.eq_ignore_ascii_case(word))
            && (parameter_starts(loaded.template.parameter, next)
                || dash_cost_starts(&loaded.template, next))
    })
}

/// A template keyword written inside a granted keyword list (`gains bushido
/// 2 and haste`, `has training`): its lexeme length and parameter kind. A
/// parameterless keyword is followed by the list, not by the end of the line,
/// so only its lexeme is claimed; a parameterized one must start its
/// parameter. The caller reads the parameter with the shared children.
pub(in crate::oracle::canonical) fn template_keyword_atom_head(
    tokens: &[RecognizedEntity],
) -> Option<(usize, KeywordTemplateParameter)> {
    loaded().templates.iter().find_map(|loaded| {
        let lexeme_matches = tokens.len() >= loaded.lexeme.len()
            && loaded
                .lexeme
                .iter()
                .zip(tokens)
                .all(|(word, token)| token.raw.eq_ignore_ascii_case(word));
        let parameter = loaded.template.parameter;
        (lexeme_matches
            && (parameter == KeywordTemplateParameter::None
                || parameter_starts(parameter, tokens.get(loaded.lexeme.len()))))
        .then_some((loaded.lexeme.len(), parameter))
    })
}

/// The items of a keyword line of several keywords (CR 702.1) of which at
/// least one is a template keyword, or `None` for any other line. Every item
/// must start with a keyword, so a comma inside one keyword's own parameter
/// (`fabricate X, where X is ...`) never splits it.
pub(in crate::oracle::canonical) fn template_keyword_line_items(
    tokens: &[RecognizedEntity],
) -> Option<Vec<(usize, usize)>> {
    let items = keyword_line_item_ranges(tokens, 0, KeywordLineSeparators::Punctuation);
    let is_template =
        |(start, end): &(usize, usize)| claimed_template(&tokens[*start..*end]).is_some();
    let is_keyword = |item: &(usize, usize)| {
        item.0 < item.1
            && (tokens[item.0].token_type == "keywordWord"
                || is_template(item)
                || parameterized_keyword_starts(&tokens[item.0..item.1]).is_some())
    };
    (items.len() >= 2 && items.iter().all(is_keyword) && items.iter().any(is_template))
        .then_some(items)
}

/// Reads a keyword line owned by a template keyword. `None` when no template
/// keyword claims the line; a claimed line that fails later fails explicitly.
pub(in crate::oracle::canonical) fn recognize_keyword_template_line(
    tokens: &[RecognizedEntity],
    text: &str,
    face_type_line: &str,
) -> Option<MachineResult<KeywordTemplateInvocation>> {
    let loaded = claimed_template(tokens)?;
    let mut cursor = OracleTokenCursor::new("keyword-template", tokens);
    Some(read_line(&mut cursor, loaded, text, face_type_line))
}

fn read_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => Ok(value),
        _ => Err(cursor.fail("a positive literal keyword count")),
    }
}

/// The count of a count keyword: a positive literal, or `X` defined by the
/// printed `, where X is ...` clause that follows it.
enum TemplateCount {
    Literal(i64),
    Variable(String),
}

fn read_count_or_variable(
    cursor: &mut OracleTokenCursor<'_>,
    text: &str,
    reminder_defines_x: bool,
) -> MachineResult<TemplateCount> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => Ok(TemplateCount::Literal(value)),
        // `Bloodthirst X (... where X is the damage dealt to your opponents
        // this turn.)` (CR 702.54c): the keyword's own X is defined by its
        // rule, which the reminder restates; no printed clause follows.
        NumericAtom::VariableX if reminder_defines_x && cursor.peek() == Some("(") => {
            reminder_where_x(cursor, text).map(TemplateCount::Variable)
        }
        NumericAtom::VariableX => read_where_x(cursor, text).map(TemplateCount::Variable),
        NumericAtom::Integer(_) => Err(cursor.fail("a positive literal keyword count")),
    }
}

/// Reads `, where X is DEFINITION [.]` up to the reminder or the end of the
/// line. The definition itself is compiled later, inside each instantiated
/// ability, by the shared where-X grammar.
/// The definition of a keyword's X its reminder restates (`Bloodthirst X
/// (This creature enters with X +1/+1 counters on it, where X is the damage
/// dealt to your opponents this turn.)`, CR 702.54c), without consuming the
/// reminder, which the template reader validates against the keyword's
/// variable definition. Only a keyword whose rules define the X variant
/// (`KeywordTemplate::variable`) accepts it.
fn reminder_where_x(cursor: &mut OracleTokenCursor<'_>, text: &str) -> MachineResult<String> {
    cursor.enter("keyword.template.parameter.reminder-where-x");
    let reminder = cursor.token_slice(cursor.position(), usize::MAX);
    let close = reminder
        .iter()
        .position(|token| token.raw == ")")
        .ok_or_else(|| cursor.fail("a reminder closing the keyword's X definition"))?;
    let body = &reminder[1..close];
    let start = body
        .windows(3)
        .position(|words| {
            words[0].raw.eq_ignore_ascii_case("where")
                && words[1].raw.eq_ignore_ascii_case("x")
                && words[2].raw.eq_ignore_ascii_case("is")
        })
        // The definition keeps its `where X is` introducer, as a printed
        // `, where X is ...` clause does (`read_where_x`): the template
        // substitutes the whole clause.
        .filter(|index| body.len() > index + 3)
        .ok_or_else(|| cursor.fail("`where X is ...` in the keyword's reminder"))?;
    let mut end = body.len();
    if end > start && body[end - 1].raw == "." {
        end -= 1;
    }
    let printed = &body[start..end];
    let (Some(first), Some(last)) = (printed.first(), printed.last()) else {
        return Err(cursor.fail("the definition of the keyword's X"));
    };
    text.get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a where-X definition inside the ability text"))
}

fn read_where_x(cursor: &mut OracleTokenCursor<'_>, text: &str) -> MachineResult<String> {
    cursor.enter("keyword.template.parameter.where-x");
    cursor.consume(",")?;
    let start = cursor.position();
    cursor.consume("where")?;
    cursor.consume("X")?;
    cursor.consume("is")?;
    let remaining = cursor.token_slice(cursor.position(), usize::MAX);
    let mut length = remaining
        .iter()
        .position(|token| token.raw == "(")
        .unwrap_or(remaining.len());
    let period = length > 0 && remaining[length - 1].raw == ".";
    if period {
        length -= 1;
    }
    cursor.require(length > 0, "the definition of the keyword's X")?;
    let end = cursor.position() + length;
    let printed = cursor.token_slice(start, end);
    let (Some(first), Some(last)) = (printed.first(), printed.last()) else {
        return Err(cursor.fail("the definition of the keyword's X"));
    };
    let definition = text
        .get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a where-X definition inside the ability text"))?;
    cursor.advance_to(end)?;
    if period {
        cursor.consume(".")?;
    }
    Ok(definition)
}

/// Whether a token is, or writes, the variable `X` (`X`, `+X/+X`).
fn writes_variable_x(token: &RecognizedEntity) -> bool {
    token
        .raw
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|part| part == "X")
}

/// Attaches the printed where-X definition to the first sentence of an
/// instantiated ability that uses X. An ability without X is unchanged.
fn attach_where_x(ability: &str, definition: &str) -> Result<String, String> {
    let tokens = recognize_oracle_entities(ability);
    let Some(first_x) = tokens.iter().position(writes_variable_x) else {
        return Ok(ability.to_string());
    };
    let period = tokens[first_x..]
        .iter()
        .find(|token| token.raw == ".")
        .ok_or_else(|| "a sentence end after the keyword's X".to_string())?;
    Ok(format!(
        "{}, {definition}{}",
        &ability[..period.span_start],
        &ability[period.span_start..]
    ))
}

fn read_mana_cost(cursor: &mut OracleTokenCursor<'_>, text: &str) -> MachineResult<String> {
    cursor.enter("keyword.template.parameter.mana-cost");
    let start = cursor.position();
    let cost = recognize_mana_cost(cursor)?;
    cursor.enter("keyword.template.parameter.mana-support");
    cost.fixed_runtime_mana_value()
        .map_err(|error| cursor.fail(error.expected()))?;
    let printed = cursor.token_slice(start, cursor.position());
    let (Some(first), Some(last)) = (printed.first(), printed.last()) else {
        return Err(cursor.fail("a printed mana cost"));
    };
    text.get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a printed mana cost inside the ability text"))
}

/// `—` COST-SEQUENCE [`.`]: the shared activation-cost sequence, returned
/// as printed (without its sentence period) to instantiate `$cost`.
fn read_cost_sequence(
    cursor: &mut OracleTokenCursor<'_>,
    template: &KeywordTemplate,
    text: &str,
) -> MachineResult<String> {
    cursor.enter("keyword.template.parameter.cost-sequence");
    cursor.require(
        pays_cost_as_activation_costs(template),
        "a mana cost for a keyword whose definition pays its cost inside a sentence",
    )?;
    cursor.consume("\u{2014}")?;
    let start = cursor.position();
    recognize_activation_cost_sequence(cursor)?;
    let printed = cursor.token_slice(start, cursor.position());
    let (Some(first), Some(last)) = (printed.first(), printed.last()) else {
        return Err(cursor.fail("a printed keyword cost"));
    };
    let cost = text
        .get(first.span_start..last.span_end)
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("a printed keyword cost inside the ability text"))?;
    // `Eternalize—[cost].` is a sentence: its period ends the cost.
    cursor.enter("keyword.template.parameter.cost-sequence.end");
    if cursor.peek() == Some(".") {
        cursor.consume(".")?;
    }
    Ok(cost)
}

fn read_line(
    cursor: &mut OracleTokenCursor<'_>,
    loaded: &'static LoadedTemplate,
    text: &str,
    face_type_line: &str,
) -> MachineResult<KeywordTemplateInvocation> {
    let template = &loaded.template;
    cursor.enter("keyword.template.lexeme");
    for word in &loaded.lexeme {
        cursor.consume(word)?;
    }
    cursor.enter("keyword.template.parameter");
    let mut arguments = KeywordTemplateArguments {
        subtypes: face_subtypes(face_type_line),
        ..KeywordTemplateArguments::default()
    };
    let mut variable_count = None;
    match template.parameter {
        KeywordTemplateParameter::None => {}
        KeywordTemplateParameter::Count => {
            match read_count_or_variable(cursor, text, template.variable.is_some())? {
                TemplateCount::Literal(count) => arguments.count = Some(count),
                TemplateCount::Variable(definition) => variable_count = Some(definition),
            }
        }
        KeywordTemplateParameter::ManaCost if cursor.peek() == Some("\u{2014}") => {
            arguments.cost = Some(read_cost_sequence(cursor, template, text)?);
        }
        KeywordTemplateParameter::ManaCost => arguments.cost = Some(read_mana_cost(cursor, text)?),
        KeywordTemplateParameter::CountThenManaCost => {
            arguments.count = Some(read_count(cursor)?);
            cursor.enter("keyword.template.parameter.dash");
            cursor.consume("\u{2014}")?;
            arguments.cost = Some(read_mana_cost(cursor, text)?);
        }
    }
    cursor.enter("keyword.template.reminder-or-complete");
    let reminder = cursor.peek() == Some("(");
    if reminder {
        let captured = read_reminder(cursor, template, &arguments, variable_count.is_some())?;
        arguments.threshold = captured.threshold;
        arguments.phyrexian = captured.phyrexian;
    }
    cursor.enter("keyword.template.complete");
    cursor.finish()?;
    if let Some(subtype) = &template.face_subtype {
        cursor.enter("keyword.template.face-subtype");
        let carries = face_type_line
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| word.eq_ignore_ascii_case(subtype));
        cursor.require(
            carries,
            "a face carrying the subtype its keyword definition names",
        )?;
    }
    if template.threshold_band.is_some() {
        // `It's an artifact creature at N+` restates an artifact face's
        // power/toughness striation (CR 722.2b). An artifact face without
        // that reminder leaves the striation of a possible box unknown.
        cursor.enter("keyword.template.threshold-band");
        let artifact = face_type_line
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| word.eq_ignore_ascii_case("Artifact"));
        match arguments.threshold {
            Some(_) => cursor.require(
                artifact,
                "an artifact face for a reminder naming its artifact-creature band",
            )?,
            None => cursor.require(
                reminder || !artifact,
                "the reminder naming the band of an artifact face's power/toughness box (CR 722.2b)",
            )?,
        }
    }
    match template.face_kind {
        // A permanent's definition (a static state check, or an entry
        // trigger such as hideaway, CR 702.75a) has no meaning on a spell face.
        Some(KeywordFaceKind::Permanent) => {
            cursor.enter("keyword.template.face-kind");
            cursor.require(
                type_line_has_permanent_card_type(face_type_line),
                "a permanent face for this keyword's permanent definition",
            )?;
        }
        // A definition about loyalty counters needs a planeswalker (CR 306.5b).
        Some(KeywordFaceKind::Planeswalker) => {
            cursor.enter("keyword.template.face-kind");
            cursor.require(
                face_type_line
                    .split(|character: char| !character.is_alphanumeric())
                    .any(|word| word.eq_ignore_ascii_case("Planeswalker")),
                "a planeswalker face for this keyword's loyalty definition",
            )?;
        }
        None => {}
    }
    cursor.enter("keyword.template.instantiate");
    let abilities = variable_definition_abilities(template, variable_count.is_some())
        .iter()
        .map(|ability| match &variable_count {
            None => instantiate(ability, &arguments),
            Some(definition) => instantiate_variable(ability, &arguments)
                .and_then(|rendered| attach_where_x(&rendered, definition)),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|expected| cursor.fail(&expected))?;
    if variable_count.is_some() {
        cursor.require(
            abilities.iter().any(|ability| {
                recognize_oracle_entities(ability)
                    .iter()
                    .any(writes_variable_x)
            }),
            "a keyword definition using its X",
        )?;
    }
    let activation_costs = template
        .activation_costs
        .as_ref()
        .map(|costs| instantiate(costs, &arguments))
        .transpose()
        .map_err(|expected| cursor.fail(&expected))?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok(KeywordTemplateInvocation {
        template,
        arguments,
        reminder,
        abilities,
        activation_costs,
        variable_count,
        trace,
    })
}

/// The arguments a matched reminder rendering captured from the printed
/// reminder.
#[derive(Default)]
struct ReminderCaptures {
    threshold: Option<i64>,
    phyrexian: Option<String>,
}

/// Reads the reminder and returns the band threshold and Phyrexian symbol
/// it names, if its matching rendering captures them (`$threshold`,
/// `$phyrexian`).
fn read_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    template: &KeywordTemplate,
    arguments: &KeywordTemplateArguments,
    variable_count: bool,
) -> MachineResult<ReminderCaptures> {
    cursor.enter("keyword.template.reminder.open");
    cursor.consume("(")?;
    let body_start = cursor.position();
    let close = body_start + cursor.token_slice(body_start, usize::MAX).len();
    cursor.require(
        close > body_start
            && cursor
                .token_slice(close - 1, close)
                .first()
                .is_some_and(|token| token.raw == ")"),
        "a reminder closing the keyword ability",
    )?;
    let body_end = close - 1;
    cursor.enter("keyword.template.reminder.body");
    let printed = cursor.token_slice(body_start, body_end);
    // A `$threshold` is one of the printed numbers: each candidate is
    // rendered and compared token by token like any other argument.
    let thresholds = std::iter::once(None)
        .chain(printed.iter().filter_map(|token| {
            let digits = token
                .raw
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>();
            digits
                .parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .map(Some)
        }))
        .collect::<Vec<_>>();
    // A `$phyrexian` is one of the printed Phyrexian mana symbols.
    let phyrexians = std::iter::once(None)
        .chain(
            printed
                .iter()
                .filter(|token| {
                    token.token_type == "manaSymbol"
                        && phyrexian_symbol_colors(&token.raw).is_some()
                })
                .map(|token| Some(token.raw.clone())),
        )
        .collect::<Vec<_>>();
    let candidates = thresholds
        .iter()
        .flat_map(|threshold| {
            phyrexians
                .iter()
                .map(move |phyrexian| (*threshold, phyrexian.clone()))
        })
        .collect::<Vec<_>>();
    let reminders = match (&template.variable, variable_count) {
        (Some(variable), true) => &variable.reminders,
        _ => &template.reminders,
    };
    let matched = reminders.iter().find_map(|reminder| {
        candidates.iter().find(|(threshold, phyrexian)| {
            let candidate = KeywordTemplateArguments {
                threshold: *threshold,
                phyrexian: phyrexian.clone(),
                ..arguments.clone()
            };
            let rendered = if variable_count {
                instantiate_variable(reminder, &candidate)
            } else {
                instantiate(reminder, &candidate)
            };
            rendered.is_ok_and(|rendering| {
                let expected = recognize_oracle_entities(&rendering);
                expected.len() == printed.len()
                    && expected.iter().zip(printed).all(|(expected, token)| {
                        token
                            .raw
                            .replace('\u{2019}', "'")
                            .eq_ignore_ascii_case(&expected.raw)
                    })
            })
        })
    });
    cursor.require(
        matched.is_some(),
        "the keyword's reminder instantiated with the printed parameter",
    )?;
    cursor.advance_to(body_end)?;
    cursor.enter("keyword.template.reminder.close");
    cursor.consume(")")?;
    Ok(matched
        .map(|(threshold, phyrexian)| ReminderCaptures {
            threshold: *threshold,
            phyrexian: phyrexian.clone(),
        })
        .unwrap_or_default())
}

/// Instantiates a definition or reminder with the printed parameter. Every
/// placeholder must have its argument; an unknown placeholder is an error.
pub(in crate::oracle::canonical) fn instantiate(
    template: &str,
    arguments: &KeywordTemplateArguments,
) -> Result<String, String> {
    instantiate_with_count(template, arguments, false)
}

/// Instantiates a definition or reminder with the variable count `X`
/// (CR 107.3): `$N` and `$Nw` write `X`, number agreement takes its plural
/// branch and `$Nrepeat[TEXT]` writes `X TEXT` (`add X {R}`). A multiple
/// (`$Ntimes[...]`) has no variable rendering and fails.
fn instantiate_variable(
    template: &str,
    arguments: &KeywordTemplateArguments,
) -> Result<String, String> {
    instantiate_with_count(template, arguments, true)
}

fn instantiate_with_count(
    template: &str,
    arguments: &KeywordTemplateArguments,
    variable: bool,
) -> Result<String, String> {
    render(template, &mut |placeholder| match placeholder {
        Placeholder::Count | Placeholder::CountWord if variable => Ok("X".to_string()),
        Placeholder::CountAgreement { many, .. } if variable => Ok(many.to_string()),
        Placeholder::CountRepeat { text } if variable => Ok(format!("X {text}")),
        Placeholder::CountMultiple { .. } if variable => {
            Err("a literal keyword count for `$Ntimes[...]`".to_string())
        }
        Placeholder::Count => arguments
            .count
            .map(|count| count.to_string())
            .ok_or_else(|| "a printed keyword count for `$N`".to_string()),
        Placeholder::CountWord => {
            let count = arguments
                .count
                .ok_or_else(|| "a printed keyword count for `$Nw`".to_string())?;
            number_word(count)
                .map(str::to_string)
                .ok_or_else(|| format!("an Oracle number word for the keyword count {count}"))
        }
        Placeholder::CountAgreement { one, many } => {
            let count = arguments
                .count
                .ok_or_else(|| "a printed keyword count for `$N{...}`".to_string())?;
            Ok(if count == 1 { one } else { many }.to_string())
        }
        Placeholder::Cost => arguments
            .cost
            .clone()
            .ok_or_else(|| "a printed keyword cost for `$cost`".to_string()),
        Placeholder::CountRepeat { text } => {
            let count = arguments
                .count
                .ok_or_else(|| "a printed keyword count for `$Nrepeat[...]`".to_string())?;
            let times = usize::try_from(count)
                .ok()
                .filter(|times| *times > 0)
                .ok_or_else(|| format!("a positive repetition count, got {count}"))?;
            Ok(text.repeat(times))
        }
        Placeholder::CountMultiple { text } => {
            let count = arguments
                .count
                .ok_or_else(|| "a printed keyword count for `$Ntimes[...]`".to_string())?;
            match count {
                1 => Ok(text.to_string()),
                2 => Ok(format!("twice {text}")),
                _ => number_word(count)
                    .map(|word| format!("{word} times {text}"))
                    .ok_or_else(|| format!("an Oracle number word for the keyword count {count}")),
            }
        }
        Placeholder::Subtypes => (!arguments.subtypes.is_empty())
            .then(|| arguments.subtypes.join(" "))
            .ok_or_else(|| "a face subtype for `$subtypes`".to_string()),
        Placeholder::Threshold => arguments
            .threshold
            .map(|threshold| threshold.to_string())
            .ok_or_else(|| "a printed band threshold for `$threshold`".to_string()),
        Placeholder::Phyrexian => arguments
            .phyrexian
            .clone()
            .ok_or_else(|| "a printed Phyrexian mana symbol for `$phyrexian`".to_string()),
        Placeholder::PhyrexianAlternatives => {
            let symbol = arguments.phyrexian.as_deref().ok_or_else(|| {
                "a printed Phyrexian mana symbol for `$phyrexianAlternatives`".to_string()
            })?;
            let colors = phyrexian_symbol_colors(symbol)
                .ok_or_else(|| format!("a Phyrexian mana symbol, got {symbol}"))?;
            Ok(match colors.as_slice() {
                [only] => format!("{{{only}}} or"),
                many => format!(
                    "{}, or",
                    many.iter()
                        .map(|color| format!("{{{color}}}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            })
        }
        Placeholder::SubtypeAlternatives => match arguments.subtypes.as_slice() {
            [] => Err("a face subtype for `$subtypeAlternatives`".to_string()),
            [only] => Ok(only.clone()),
            [first, second] => Ok(format!("{first} and/or {second}")),
            [init @ .., last] => Ok(format!("{}, and/or {last}", init.join(", "))),
        },
    })
}

/// Renders a template with the symbolic parameters of its CR definition
/// (`N`, `[cost]`, the plural agreement branch). Used to check that a row
/// quotes its cached rules clause.
pub(in crate::oracle::canonical) fn render_rules_form(template: &str) -> Result<String, String> {
    render(template, &mut |placeholder| {
        Ok(match placeholder {
            Placeholder::Count | Placeholder::CountWord => "N".to_string(),
            Placeholder::CountAgreement { many, .. } => many.to_string(),
            Placeholder::CountRepeat { text } => format!("N {text}"),
            Placeholder::CountMultiple { text } => format!("N times {text}"),
            Placeholder::Cost => "[cost]".to_string(),
            // A definition quotes the CR's symbolic form: a face's own
            // subtypes occur only in reminders.
            Placeholder::Subtypes | Placeholder::SubtypeAlternatives => {
                return Err("no face-subtype placeholder in a rules definition".to_string());
            }
            Placeholder::Threshold => {
                return Err("no reminder threshold placeholder in a rules definition".to_string());
            }
            Placeholder::Phyrexian | Placeholder::PhyrexianAlternatives => {
                return Err("no reminder Phyrexian placeholder in a rules definition".to_string());
            }
        })
    })
}

enum Placeholder<'a> {
    Count,
    CountWord,
    CountAgreement {
        one: &'a str,
        many: &'a str,
    },
    /// `$Nrepeat[TEXT]`: TEXT written N times.
    CountRepeat {
        text: &'a str,
    },
    /// `$Ntimes[TEXT]`: TEXT, `twice TEXT`, `three times TEXT`, ...
    CountMultiple {
        text: &'a str,
    },
    Cost,
    Subtypes,
    SubtypeAlternatives,
    /// `$threshold`: a band threshold captured from the printed reminder.
    Threshold,
    /// `$phyrexian`: a Phyrexian mana symbol captured from the reminder.
    Phyrexian,
    /// `$phyrexianAlternatives`: that symbol's colored payments (`{B} or`).
    PhyrexianAlternatives,
}

fn render(
    template: &str,
    resolve: &mut dyn FnMut(Placeholder<'_>) -> Result<String, String>,
) -> Result<String, String> {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(dollar) = rest.find('$') {
        output.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        let name_length = after
            .find(|character: char| !character.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let (name, tail) = after.split_at(name_length);
        rest = match name {
            "N" if tail.starts_with('{') => {
                let close = tail
                    .find('}')
                    .ok_or_else(|| "a closing `}` after `$N{`".to_string())?;
                let (one, many) = tail[1..close]
                    .split_once('|')
                    .ok_or_else(|| "`$N{ONE|MANY}` with two branches".to_string())?;
                let one = render(one, resolve)?;
                let many = render(many, resolve)?;
                output.push_str(&resolve(Placeholder::CountAgreement {
                    one: &one,
                    many: &many,
                })?);
                &tail[close + 1..]
            }
            "N" => {
                output.push_str(&resolve(Placeholder::Count)?);
                tail
            }
            "Nw" => {
                output.push_str(&resolve(Placeholder::CountWord)?);
                tail
            }
            "Nrepeat" | "Ntimes" => {
                let close = tail
                    .strip_prefix('[')
                    .and_then(|inner| inner.find(']'))
                    .ok_or_else(|| format!("`${name}[TEXT]` with a bracketed text"))?;
                let text = render(&tail[1..=close], resolve)?;
                output.push_str(&resolve(if name == "Nrepeat" {
                    Placeholder::CountRepeat { text: &text }
                } else {
                    Placeholder::CountMultiple { text: &text }
                })?);
                &tail[close + 2..]
            }
            "subtypes" => {
                output.push_str(&resolve(Placeholder::Subtypes)?);
                tail
            }
            "subtypeAlternatives" => {
                output.push_str(&resolve(Placeholder::SubtypeAlternatives)?);
                tail
            }
            "threshold" => {
                output.push_str(&resolve(Placeholder::Threshold)?);
                tail
            }
            "phyrexian" => {
                output.push_str(&resolve(Placeholder::Phyrexian)?);
                tail
            }
            "phyrexianAlternatives" => {
                output.push_str(&resolve(Placeholder::PhyrexianAlternatives)?);
                tail
            }
            "cost" => {
                output.push_str(&resolve(Placeholder::Cost)?);
                tail
            }
            other => {
                return Err(format!(
                    "a known keyword template placeholder, got `${other}`"
                ));
            }
        };
    }
    output.push_str(rest);
    Ok(output)
}

#[cfg(test)]
#[path = "keyword_template_tests.rs"]
mod tests;

/// The abilities a keyword line instantiates: the X variant's own
/// definition when the rules give it one (CR 702.54c), else the counted
/// definition.
fn variable_definition_abilities(template: &KeywordTemplate, variable: bool) -> &[String] {
    match (&template.variable, variable) {
        (Some(definition), true) => &definition.abilities,
        _ => &template.abilities,
    }
}
