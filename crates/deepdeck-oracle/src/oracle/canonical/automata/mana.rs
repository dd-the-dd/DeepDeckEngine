use super::super::{MachineResult, OracleTokenCursor};
use super::{
    AddAnyColorAmountManaEffectNode, AddAnyColorManaEffectNode, AddCountedManaEffectNode,
    AddFixedManaEffectNode, AddManaChoiceEffectNode, AddManaEffectNode, AddScopedManaEffectNode,
    AddStoredColorManaEffectNode, ManaChoiceDomain, ManaColorDistribution, ManaCostNode,
    ManaTypeNode, NumericAtom, NumericExpression, ObjectCardType, ObjectControllerScope,
    ObjectKind, ObjectPredicate, PermanentCountMeasure, recognize_fixed_mana_sequence,
    recognize_numeric_atom, recognize_object_query,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddFixedManaChoiceState {
    Action,
    Option,
    ConnectorOrComplete,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManaChoiceConnector {
    Comma,
    Or,
    CommaOr,
}

/// Recognizes one or more alternative fixed-mana outputs. `or` belongs to
/// this mana-choice parent rather than to an effect-sequence or Boolean
/// grammar; every branch remains an independently parsed fixed mana sequence.
fn recognize_add_fixed_mana_or_choice_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    let mut state = AddFixedManaChoiceState::Action;
    let mut options = Vec::new();
    let mut connectors = Vec::new();
    loop {
        state = match state {
            AddFixedManaChoiceState::Action => {
                cursor.enter("effect.add-fixed-mana-choice.action");
                consume_add_head(cursor)?;
                AddFixedManaChoiceState::Option
            }
            AddFixedManaChoiceState::Option => {
                cursor.enter("effect.add-fixed-mana-choice.option");
                if !options.is_empty() && stored_color_production_starts(cursor, 0) {
                    // `{W} or one mana of the chosen color`: the last
                    // alternative reads the source's stored color.
                    cursor.require(
                        valid_choice_connectors(options.len() + 1, &connectors),
                        "a canonical fixed-mana choice list",
                    )?;
                    return recognize_stored_color_production(cursor, options);
                }
                options.push(recognize_fixed_mana_sequence(cursor)?);
                AddFixedManaChoiceState::ConnectorOrComplete
            }
            AddFixedManaChoiceState::ConnectorOrComplete => {
                cursor.enter("effect.add-fixed-mana-choice.connector-or-complete");
                // A comma continues this choice list only before another
                // mana option or its final `or`; any other comma is an
                // effect-sequence boundary owned by the enclosing parent.
                let effect_connector = cursor.peek() == Some(",")
                    && !cursor
                        .peek_ahead(1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("or") || raw.starts_with('{'));
                if effect_connector {
                    AddFixedManaChoiceState::Complete
                } else if cursor.peek().is_some_and(|raw| raw == ",") {
                    cursor.consume(",")?;
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                    {
                        cursor.consume("or")?;
                        connectors.push(ManaChoiceConnector::CommaOr);
                    } else {
                        connectors.push(ManaChoiceConnector::Comma);
                    }
                    AddFixedManaChoiceState::Option
                } else if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                {
                    cursor.consume("or")?;
                    connectors.push(ManaChoiceConnector::Or);
                    AddFixedManaChoiceState::Option
                } else {
                    AddFixedManaChoiceState::Complete
                }
            }
            AddFixedManaChoiceState::Complete => {
                cursor.enter("effect.add-fixed-mana-choice.complete");
                let valid_connectors = valid_choice_connectors(options.len(), &connectors);
                cursor.require(valid_connectors, "a canonical fixed-mana choice list")?;
                return match options.len() {
                    0 => Err(cursor.fail("one or more fixed-mana output options")),
                    1 => Ok(AddManaEffectNode::Fixed(AddFixedManaEffectNode {
                        mana: options.pop().expect("one fixed-mana option"),
                    })),
                    _ => Ok(AddManaEffectNode::Choice(AddManaChoiceEffectNode {
                        options,
                    })),
                };
            }
        };
    }
}

/// `A or B`, `A, B, or C`: the connectors of a list of `count` options.
fn valid_choice_connectors(count: usize, connectors: &[ManaChoiceConnector]) -> bool {
    match count {
        0 => false,
        1 => connectors.is_empty(),
        2 => connectors == [ManaChoiceConnector::Or],
        _ => {
            connectors.len() + 1 == count
                && connectors.split_last().is_some_and(|(last, prefix)| {
                    *last == ManaChoiceConnector::CommaOr
                        && prefix
                            .iter()
                            .all(|connector| *connector == ManaChoiceConnector::Comma)
                })
        }
    }
}

/// `N mana of the chosen color` at `offset`: a production of the color the
/// source stored as it entered (CR 614.12, 106.1).
fn stored_color_production_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(1, "mana") && word(2, "of") && word(3, "the") && word(4, "chosen") && word(5, "color")
}

/// `N mana of the chosen color`, after the fixed alternatives read before it.
/// The card-level binding proves the entry choice that stores the color.
fn recognize_stored_color_production(
    cursor: &mut OracleTokenCursor<'_>,
    alternatives: Vec<ManaCostNode>,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-stored-color-mana.amount");
    let amount = literal_mana_amount(&NumericExpression::Atom(recognize_numeric_atom(cursor)?))
        .ok_or_else(|| cursor.fail("a positive literal amount of the chosen color"))?;
    cursor.enter("effect.add-stored-color-mana.color");
    cursor.consume_phrase(&["mana", "of", "the", "chosen", "color"])?;
    Ok(AddManaEffectNode::StoredColor(
        AddStoredColorManaEffectNode {
            amount,
            alternatives,
        },
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddAnyColorManaState {
    Action,
    Amount,
    ManaNoun,
    Of,
    Any,
    Color,
    Complete,
}

/// Recognizes unrestricted `Add <literal> mana of any color` production.
/// Numeric amount and color vocabulary stay owned by their shared children;
/// spending restrictions and scoped color domains belong to separate parents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManaOutputDomain {
    Color,
    Type,
}

pub(in crate::oracle::canonical) fn recognize_add_any_color_mana_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddAnyColorManaEffectNode> {
    let (amount, _, distribution) = recognize_add_any_mana_head(cursor, false)?;
    cursor.enter("effect.add-any-color-mana.literal-amount");
    let amount = literal_mana_amount(&amount)
        .ok_or_else(|| cursor.fail("a positive literal mana amount"))?;
    Ok(AddAnyColorManaEffectNode {
        amount,
        distribution,
    })
}

/// The positive literal of a mana amount, when the amount is one.
fn literal_mana_amount(amount: &NumericExpression) -> Option<i64> {
    match amount {
        NumericExpression::Atom(NumericAtom::Integer(value)) if *value > 0 => Some(*value),
        _ => None,
    }
}

/// The amount slot of a color-choice production: a positive literal, the
/// variable X, or the event's `that much`/`that many`, all read by the shared
/// numeric children. A literal stays the positive quantity it always was.
fn recognize_mana_amount(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumericExpression> {
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        return super::recognize_that_many_event_value(cursor, None);
    }
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => Ok(NumericExpression::from(value)),
        NumericAtom::VariableX => Ok(NumericExpression::Atom(NumericAtom::VariableX)),
        NumericAtom::Integer(_) => {
            cursor.enter("effect.add-any-color-mana.positive-amount");
            Err(cursor.fail("a positive mana amount, X, or `that much`"))
        }
    }
}

fn recognize_add_any_mana_head(
    cursor: &mut OracleTokenCursor<'_>,
    allow_types: bool,
) -> MachineResult<(NumericExpression, ManaOutputDomain, ManaColorDistribution)> {
    let mut output_domain = ManaOutputDomain::Color;
    let mut distribution = ManaColorDistribution::OneColor;
    let mut state = AddAnyColorManaState::Action;
    let mut amount = None;
    loop {
        state = match state {
            AddAnyColorManaState::Action => {
                cursor.enter("effect.add-any-color-mana.action");
                consume_add_head(cursor)?;
                AddAnyColorManaState::Amount
            }
            AddAnyColorManaState::Amount => {
                cursor.enter("effect.add-any-color-mana.amount");
                amount = Some(recognize_mana_amount(cursor)?);
                AddAnyColorManaState::ManaNoun
            }
            AddAnyColorManaState::ManaNoun => {
                cursor.enter("effect.add-any-color-mana.mana-noun");
                let token = cursor.consume_type("costWord")?;
                cursor.require(token.raw.eq_ignore_ascii_case("mana"), "the mana noun")?;
                AddAnyColorManaState::Of
            }
            AddAnyColorManaState::Of => {
                cursor.enter("effect.add-any-color-mana.of");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("in"))
                {
                    // `in any combination of colors`: one independent color
                    // choice per mana.
                    cursor.enter("effect.add-any-color-mana.combination");
                    cursor.consume_phrase(&["in", "any", "combination", "of", "colors"])?;
                    distribution = ManaColorDistribution::AnyCombination;
                    AddAnyColorManaState::Complete
                } else {
                    cursor.consume("of")?;
                    AddAnyColorManaState::Any
                }
            }
            AddAnyColorManaState::Any => {
                cursor.enter("effect.add-any-color-mana.any");
                cursor.consume("any")?;
                AddAnyColorManaState::Color
            }
            AddAnyColorManaState::Color => {
                cursor.enter("effect.add-any-color-mana.color");
                if allow_types
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("type"))
                {
                    cursor.consume_type("propertyWord")?;
                    cursor.enter("effect.add-any-color-mana.type-amount");
                    cursor.require(
                        amount
                            .as_ref()
                            .and_then(literal_mana_amount)
                            .is_some_and(|amount| amount <= i64::from(i32::MAX)),
                        "a positive mana type amount representable by the runtime i32 quantity",
                    )?;
                    output_domain = ManaOutputDomain::Type;
                } else {
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("one"))
                    {
                        // `any one color`: the explicit single-color form.
                        cursor.enter("effect.add-any-color-mana.one-color");
                        cursor.consume("one")?;
                        cursor.require(
                            cursor
                                .peek()
                                .is_some_and(|raw| raw.eq_ignore_ascii_case("color")),
                            "the singular `color` after `any one`",
                        )?;
                    }
                    cursor.consume_type("colorNoun")?;
                }
                AddAnyColorManaState::Complete
            }
            AddAnyColorManaState::Complete => {
                cursor.enter("effect.add-any-color-mana.complete");
                return Ok((
                    cursor.require_value(amount, "a populated mana amount")?,
                    output_domain,
                    distribution,
                ));
            }
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LandColorDomainState {
    Relative,
    Determiner,
    LandSelector,
    Capability,
    Production,
    Complete,
}

/// Recognizes the relative color domain `that a land CONTROLLER could
/// produce`. Land identity and controller relation are delegated to the same
/// object-query child used by targeting and set grammars.
fn recognize_land_color_domain(
    cursor: &mut OracleTokenCursor<'_>,
    amount: NumericExpression,
    output_domain: ManaOutputDomain,
) -> MachineResult<AddScopedManaEffectNode> {
    cursor.enter("effect.add-land-color-domain.amount");
    let amount = literal_mana_amount(&amount)
        .ok_or_else(|| cursor.fail("a positive literal amount for a scoped color domain"))?;
    let mut state = LandColorDomainState::Relative;
    let mut controller = None;
    loop {
        state = match state {
            LandColorDomainState::Relative => {
                cursor.enter("effect.add-land-color-domain.relative");
                cursor.consume("that")?;
                LandColorDomainState::Determiner
            }
            LandColorDomainState::Determiner => {
                cursor.enter("effect.add-land-color-domain.determiner");
                let determiner = cursor.consume_type("quantifierWord")?;
                cursor.require(
                    determiner.raw.eq_ignore_ascii_case("a")
                        || determiner.raw.eq_ignore_ascii_case("an"),
                    "an indefinite object determiner",
                )?;
                LandColorDomainState::LandSelector
            }
            LandColorDomainState::LandSelector => {
                cursor.enter("effect.add-land-color-domain.land-selector");
                let query = recognize_object_query(cursor)?;
                cursor.enter("effect.add-land-color-domain.land-selector.validation");
                cursor.require(
                    matches!(
                        query.predicate,
                        ObjectPredicate::CardType(ObjectCardType::Land)
                    ),
                    "the Land card type as the color-producing object",
                )?;
                cursor.enter("effect.add-land-color-domain.controller-scope");
                cursor.require(
                    query.controller == Some(match output_domain {
                        ManaOutputDomain::Color => ObjectControllerScope::OpponentOfAbilityController,
                        ManaOutputDomain::Type => ObjectControllerScope::AbilityController,
                    }),
                    "a runtime-supported land-controller relation for the selected color/type domain",
                )?;
                controller = query.controller;
                LandColorDomainState::Capability
            }
            LandColorDomainState::Capability => {
                cursor.enter("effect.add-land-color-domain.capability");
                let modal = cursor.consume_type("modalWord")?;
                cursor.require(modal.raw.eq_ignore_ascii_case("could"), "the `could` modal")?;
                LandColorDomainState::Production
            }
            LandColorDomainState::Production => {
                cursor.enter("effect.add-land-color-domain.production");
                let action = cursor.consume_type("actionWord")?;
                cursor.require(
                    action.raw.eq_ignore_ascii_case("produce"),
                    "the `produce` mana action",
                )?;
                LandColorDomainState::Complete
            }
            LandColorDomainState::Complete => {
                cursor.enter("effect.add-land-color-domain.complete");
                return Ok(AddScopedManaEffectNode {
                    amount,
                    domain: match output_domain {
                        ManaOutputDomain::Color => {
                            ManaChoiceDomain::LandColorsControlledBy(cursor.require_value(
                                controller,
                                "a populated land-controller relation",
                            )?)
                        }
                        ManaOutputDomain::Type => {
                            ManaChoiceDomain::LandTypesControlledByAbilityController
                        }
                    },
                });
            }
        };
    }
}

/// `Add {S} for each COUNTABLE`: the production keeps its fixed symbol and the
/// shared count child supplies the multiplier. Only counts the mana runtime
/// evaluates with the ability source are admitted.
fn recognize_optional_mana_for_each_count(
    cursor: &mut OracleTokenCursor<'_>,
    production: AddManaEffectNode,
) -> MachineResult<AddManaEffectNode> {
    if !super::for_each_count_starts(cursor) {
        return Ok(production);
    }
    cursor.enter("effect.add-mana.for-each.production");
    let alternatives = match &production {
        AddManaEffectNode::Fixed(_) => None,
        // `{R} or {G} for each Raccoon you control`.
        AddManaEffectNode::Choice(choice) => Some(choice.options.clone()),
        _ => {
            return Err(cursor
                .fail("one fixed mana symbol, or alternative symbols, before a `for each` count"));
        }
    };
    let count = super::recognize_for_each_count(cursor)?;
    cursor.enter("effect.add-mana.for-each.count");
    cursor.require(
        match &count {
            NumericExpression::PermanentCount(node) => {
                node.measure == PermanentCountMeasure::Objects
            }
            NumericExpression::CountCounters { .. } => true,
            // The number this activation's cost chose (`for each storage
            // counter removed this way`): a declared value of the activation.
            NumericExpression::Quantity(quantity) => {
                matches!(quantity.as_ref(), super::NumericQuantity::CostChosenAmount)
                    || crate::oracle::canonical::effects::lower_numeric_expression(&count).is_some()
            }
            // Only zone counts with a holder every evaluator reads.
            NumericExpression::CountQuery(query) => {
                crate::oracle::canonical::effects::lower_scoped_object_query_amount(query).is_some()
            }
            // Any other count the shared numeric lowering represents (`for
            // each card you've drawn this turn`, `for each card revealed this
            // way`); the runtime support check of the produced value decides
            // whether it is evaluated when the mana is produced.
            _ => crate::oracle::canonical::effects::lower_numeric_expression(&count).is_some(),
        },
        "a count the shared numeric lowering represents in a mana production",
    )?;
    if let Some(options) = alternatives {
        return alternative_types_for_each(cursor, &options, count);
    }
    let AddManaEffectNode::Fixed(fixed) = &production else {
        unreachable!("only fixed or alternative productions reach the count");
    };
    cursor.enter("effect.add-mana.for-each.multiplicity");
    let (symbol, multiplicity) = fixed
        .mana
        .repeated_mana_symbol()
        .ok_or_else(|| cursor.fail("one whole-mana symbol repeated before a `for each` count"))?;
    let amount = super::scale_by_for_each_count(
        &NumericExpression::from(i64::try_from(multiplicity).unwrap_or(i64::MAX)),
        count,
    )
    .ok_or_else(|| cursor.fail("a positive literal mana multiplicity"))?;
    Ok(AddManaEffectNode::Counted(AddCountedManaEffectNode {
        symbol,
        amount,
    }))
}

/// The written width of the production verb: `add`, or `add an additional`
/// (`its controller adds an additional {G}`). `additional` only says that the
/// mana comes on top of what the event's mana ability produced (CR 605.1b,
/// 106.4); the production itself is the ordinary one.
fn add_head_width(cursor: &OracleTokenCursor<'_>) -> usize {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(1, "an") && word(2, "additional") {
        3
    } else {
        1
    }
}

/// Consumes `add` and an optional `an additional` (see [`add_head_width`]).
fn consume_add_head(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let additional = add_head_width(cursor) == 3;
    cursor.consume("add")?;
    if additional {
        cursor.enter("effect.add-mana.additional");
        cursor.consume_phrase(&["an", "additional"])?;
    }
    Ok(())
}

/// `that NOUN produced` after `any type`: the types of mana the event's
/// permanent just produced (CR 106.1b, 605.1b). Lexical lookahead only.
fn produced_mana_domain_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && (1..6)
            .map_while(|offset| cursor.peek_ahead(offset))
            .take_while(|raw| !matches!(*raw, "." | "," | ";"))
            .any(|raw| raw.eq_ignore_ascii_case("produced"))
}

/// `N mana of any type that NOUN produced`: one type among the mana the
/// permanent of the triggering mana ability produced (CR 106.1b, 605.1b,
/// 106.11a). The noun names the event's permanent, which the trigger frame
/// must bind; the production is read from the event record at resolution.
fn recognize_produced_mana_domain(
    cursor: &mut OracleTokenCursor<'_>,
    amount: NumericExpression,
    output_domain: ManaOutputDomain,
) -> MachineResult<AddScopedManaEffectNode> {
    cursor.enter("effect.add-produced-mana-type.amount");
    let amount = literal_mana_amount(&amount)
        .ok_or_else(|| cursor.fail("a positive literal amount of a produced mana type"))?;
    cursor.enter("effect.add-produced-mana-type.domain");
    cursor.require(
        output_domain == ManaOutputDomain::Type,
        "`any type` before the mana an event's permanent produced",
    )?;
    cursor.enter("effect.add-produced-mana-type.object");
    cursor.consume("that")?;
    cursor.require(
        super::installed_binding_environment(cursor)
            .frame
            .event_object
            .is_some(),
        "a permanent tapped for mana bound by the triggering event",
    )?;
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none(),
        "the event's permanent without another controller relation",
    )?;
    cursor.enter("effect.add-produced-mana-type.verb");
    cursor.consume("produced")?;
    Ok(AddScopedManaEffectNode {
        amount,
        domain: ManaChoiceDomain::EventProducedTypes,
    })
}

// ---------------------------------------------------------------------------
// Production amounts and constrained palettes (CR 106.1, 106.4, 608.2d)
//
// ```text
// Production := AMOUNT SYMBOL ["or" AMOUNT SYMBOL]          (Counted / palette)
//             | "an amount of" SYMBOL "equal to" EXPR        (Counted)
//             | GROUP ["and" GROUP]                          (Constrained)
// GROUP      := AMOUNT "mana" PALETTE [POSTFIX]
//             | "an amount of mana" PALETTE "equal to" EXPR
// AMOUNT     := N | X | "that much"
// PALETTE    := "in any combination of" SYMBOL-LIST           (any combination)
//             | "of different colors"                        (pairwise different)
//             | "of that color"                              (chosen this resolution)
//             | "of any" ("one" | "other") "color"           (one color)
// POSTFIX    := "for each" COUNT | ", where X is" EXPR
// ```
//
// The amount is always the shared numeric expression; the palette names the
// mana types one group may produce and how its units share them. Two groups
// joined by `and ... any other color` produce different colors.

/// The mana types one production group may produce (CR 106.1b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaPaletteNode {
    /// The listed types (`{R} and/or {G}`, `{G} or {W}`), or the five colors
    /// when the phrase names any color.
    Types(Vec<ManaTypeNode>),
    /// `of that color`: the color an earlier `choose a color` instruction of
    /// the same program bound (CR 608.2d). The program lowering proves the
    /// producer; without it the reference is refused.
    ResolutionChosenColor,
}

/// How the units of one group share the palette's types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaGroupDistribution {
    /// Every unit of the group has one chosen type (`any one color`,
    /// `X {G} or X {W}`).
    OneType,
    /// Each unit's type is chosen independently (`in any combination of`,
    /// `{R} or {G} for each ...`).
    AnyCombination,
    /// The units have pairwise different colors (`of different colors`).
    PairwiseDifferent,
}

/// The amount of one group: the shared numeric expression, or the devotion
/// to the group's own chosen color (`equal to your devotion to that color`),
/// which is only defined once the color is chosen (CR 700.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaGroupAmount {
    Expression(NumericExpression),
    DevotionToChosenColor,
}

/// One group of a constrained production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ManaGroupNode {
    pub amount: ManaGroupAmount,
    pub palette: ManaPaletteNode,
    pub distribution: ManaGroupDistribution,
}

/// A production of one or more groups (`two mana of any one color and two
/// mana of any other color`). `distinct_group_types` requires the one-type
/// groups to produce pairwise different types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ConstrainedManaNode {
    pub groups: Vec<ManaGroupNode>,
    pub distinct_group_types: bool,
}

impl ConstrainedManaNode {
    /// Whether a group reads the color chosen on resolution.
    pub(in crate::oracle::canonical) fn reads_resolution_color(&self) -> bool {
        self.groups
            .iter()
            .any(|group| group.palette == ManaPaletteNode::ResolutionChosenColor)
    }
}

/// The five colors, in WUBRG order (CR 105.1).
fn five_colors() -> Vec<ManaTypeNode> {
    use crate::oracle::characteristic_vocabulary::CardColor;
    [
        CardColor::White,
        CardColor::Blue,
        CardColor::Black,
        CardColor::Red,
        CardColor::Green,
    ]
    .into_iter()
    .map(ManaTypeNode::Color)
    .collect()
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn mana_symbol_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .is_some_and(|token| token.token_type == "manaSymbol")
}

/// The width of a production amount written at `offset`: `N`, `X`, `that
/// much`. Pure lookahead; the shared numeric child still proves the value.
fn production_amount_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word_is(cursor, offset, "that")
        && (word_is(cursor, offset + 1, "much") || word_is(cursor, offset + 1, "many"))
    {
        return Some(2);
    }
    let raw = cursor.peek_ahead(offset)?;
    (raw.eq_ignore_ascii_case("x")
        || super::super::parse_number_word(raw).is_some()
        || raw.parse::<i64>().is_ok())
    .then_some(1)
}

/// `AMOUNT {S}` at `offset` (`six {R}`, `X {G}`, `that much {C}`).
fn prenominal_symbol_amount_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    production_amount_width(cursor, offset)
        .is_some_and(|width| mana_symbol_at(cursor, offset + width))
}

/// `an amount of {S}` at `offset`.
fn amount_of_symbol_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_is(cursor, offset, "an")
        && word_is(cursor, offset + 1, "amount")
        && word_is(cursor, offset + 2, "of")
        && mana_symbol_at(cursor, offset + 3)
}

/// The offset of the `mana` noun of a group whose amount starts at `offset`.
fn group_mana_noun(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let noun = if word_is(cursor, offset, "an")
        && word_is(cursor, offset + 1, "amount")
        && word_is(cursor, offset + 2, "of")
    {
        offset + 3
    } else {
        offset + production_amount_width(cursor, offset)?
    };
    word_is(cursor, noun, "mana").then_some(noun)
}

/// `of any [one] color and AMOUNT mana of any other color` after the noun.
fn other_color_group_follows(cursor: &OracleTokenCursor<'_>, noun: usize) -> bool {
    if !(word_is(cursor, noun + 1, "of") && word_is(cursor, noun + 2, "any")) {
        return false;
    }
    let color = if word_is(cursor, noun + 3, "one") {
        noun + 4
    } else {
        noun + 3
    };
    word_is(cursor, color, "color")
        && word_is(cursor, color + 1, "and")
        && group_mana_noun(cursor, color + 2).is_some_and(|second| {
            word_is(cursor, second + 1, "of")
                && word_is(cursor, second + 2, "any")
                && word_is(cursor, second + 3, "other")
        })
}

/// Whether the production at `offset` is a constrained group: its palette
/// clause after the mana noun names listed types, different colors, the
/// resolution's chosen color, another group, or `an amount of mana`.
fn constrained_production_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let Some(noun) = group_mana_noun(cursor, offset) else {
        return false;
    };
    (word_is(cursor, noun + 1, "in")
        && word_is(cursor, noun + 2, "any")
        && word_is(cursor, noun + 3, "combination")
        && word_is(cursor, noun + 4, "of")
        && mana_symbol_at(cursor, noun + 5))
        || (word_is(cursor, noun + 1, "of")
            && word_is(cursor, noun + 2, "different")
            && word_is(cursor, noun + 3, "colors"))
        || (word_is(cursor, noun + 1, "of")
            && word_is(cursor, noun + 2, "that")
            && word_is(cursor, noun + 3, "color"))
        || other_color_group_follows(cursor, noun)
        || word_is(cursor, offset, "an")
}

/// One produced mana symbol, read by the shared fixed-mana child: exactly
/// one whole symbol of a mana type.
fn recognize_single_produced_type(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaTypeNode> {
    let mana = recognize_fixed_mana_sequence(cursor)?;
    cursor.enter("effect.add-mana.symbol-amount.symbol");
    let (symbol, multiplicity) = cursor.require_value(
        mana.repeated_mana_symbol(),
        "one whole mana symbol after its amount",
    )?;
    cursor.require(multiplicity == 1, "one mana symbol after its amount")?;
    cursor.require_value(
        ManaTypeNode::from_symbol(&format!("{{{symbol}}}")),
        "a mana type symbol",
    )
}

/// A postposed `, where X is EXPR` defines a production amount of X (CR
/// 107.3): read right after the production it binds. Without one, X stays
/// the variable the enclosing sequence or card composition binds.
fn define_postposed_x(
    cursor: &mut OracleTokenCursor<'_>,
    amount: NumericExpression,
) -> MachineResult<NumericExpression> {
    if amount == NumericExpression::Atom(NumericAtom::VariableX)
        && super::where_x_definition_starts(cursor)
    {
        return super::recognize_where_x_definition(cursor);
    }
    Ok(amount)
}

/// The amount of a production must be one the shared numeric lowering
/// represents: the runtime evaluates it when the mana is produced. An amount
/// read from a target an earlier action of the program declared (`Counter
/// target spell. ... add an amount of {C} equal to that spell's mana value`)
/// is lowered by that program, which binds the target or refuses it.
fn require_lowered_amount(
    cursor: &mut OracleTokenCursor<'_>,
    state: &'static str,
    amount: &NumericExpression,
) -> MachineResult<()> {
    cursor.enter(state);
    cursor.require(
        amount.requires_target_binding()
            || crate::oracle::canonical::effects::lower_numeric_expression(amount).is_some(),
        "a mana amount the shared numeric lowering represents",
    )
}

/// `Add six {R}`, `add that much {C}`, `Add X {G}[, where X is EXPR]`, and
/// `Add X {G} or X {W}`: one fixed type, or one type among the listed ones,
/// times the shared amount.
fn recognize_prenominal_symbol_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-mana.symbol-amount.action");
    consume_add_head(cursor)?;
    cursor.enter("effect.add-mana.symbol-amount.amount");
    let amount = recognize_mana_amount(cursor)?;
    let mut types = vec![recognize_single_produced_type(cursor)?];
    // `X {G} or X {W}`: one type among the listed alternatives, each with
    // the same amount (CR 106.1b).
    while word_is(cursor, 0, "or") && prenominal_symbol_amount_starts(cursor, 1) {
        cursor.enter("effect.add-mana.symbol-amount.alternative");
        cursor.consume("or")?;
        let alternative = recognize_mana_amount(cursor)?;
        cursor.require(
            alternative == amount,
            "the same amount for every alternative mana type",
        )?;
        let mana_type = recognize_single_produced_type(cursor)?;
        cursor.require(
            !types.contains(&mana_type),
            "distinct alternative mana types",
        )?;
        types.push(mana_type);
    }
    let amount = define_postposed_x(cursor, amount)?;
    require_lowered_amount(cursor, "effect.add-mana.symbol-amount.runtime", &amount)?;
    Ok(constrained_production(ConstrainedManaNode {
        groups: vec![ManaGroupNode {
            amount: ManaGroupAmount::Expression(amount),
            palette: ManaPaletteNode::Types(types),
            distribution: ManaGroupDistribution::OneType,
        }],
        distinct_group_types: false,
    }))
}

/// `Add an amount of {S} equal to EXPR`: the fixed type times the shared
/// `equal to` amount (devotion, a property, a count, a sacrificed object).
fn recognize_amount_of_symbol(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-mana.amount-of.action");
    consume_add_head(cursor)?;
    cursor.consume_phrase(&["an", "amount", "of"])?;
    let mana_type = recognize_single_produced_type(cursor)?;
    cursor.enter("effect.add-mana.amount-of.equal");
    cursor.consume_phrase(&["equal", "to"])?;
    let amount = super::recognize_equal_to_amount_expression(cursor, None)?;
    require_lowered_amount(cursor, "effect.add-mana.amount-of.runtime", &amount)?;
    Ok(constrained_production(ConstrainedManaNode {
        groups: vec![ManaGroupNode {
            amount: ManaGroupAmount::Expression(amount),
            palette: ManaPaletteNode::Types(vec![mana_type]),
            distribution: ManaGroupDistribution::OneType,
        }],
        distinct_group_types: false,
    }))
}

/// `{U}, {B}, and/or {R}` / `{R} and/or {G}`: two or more distinct mana
/// types, the last joined by `and/or` (`or` and `and` are also read).
fn recognize_mana_type_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<ManaTypeNode>> {
    cursor.enter("effect.add-mana.palette.list");
    let mut types = vec![recognize_single_produced_type(cursor)?];
    loop {
        let comma = cursor.peek() == Some(",");
        let offset = usize::from(comma);
        let last = ["and/or", "or", "and"]
            .iter()
            .any(|connector| word_is(cursor, offset, connector));
        if comma && mana_symbol_at(cursor, 1) {
            cursor.consume(",")?;
        } else if last && mana_symbol_at(cursor, offset + 1) {
            if comma {
                cursor.consume(",")?;
            }
            let connector = cursor.peek().unwrap_or_default().to_owned();
            cursor.consume(&connector)?;
            let mana_type = recognize_single_produced_type(cursor)?;
            cursor.require(!types.contains(&mana_type), "distinct listed mana types")?;
            types.push(mana_type);
            return Ok(types);
        } else {
            return Err(cursor.fail("a final `and/or` before the last listed mana type"));
        }
        let mana_type = recognize_single_produced_type(cursor)?;
        cursor.require(!types.contains(&mana_type), "distinct listed mana types")?;
        types.push(mana_type);
    }
}

/// One group: amount, the `mana` noun, its palette and the postposed amount
/// forms. `other` is the second group of `... and N mana of any other color`.
fn recognize_mana_group(
    cursor: &mut OracleTokenCursor<'_>,
    other: bool,
) -> MachineResult<ManaGroupNode> {
    cursor.enter("effect.add-mana.group.amount");
    let deferred = word_is(cursor, 0, "an") && word_is(cursor, 1, "amount");
    let written = if deferred {
        cursor.consume_phrase(&["an", "amount", "of"])?;
        None
    } else {
        Some(recognize_mana_amount(cursor)?)
    };
    cursor.enter("effect.add-mana.group.mana-noun");
    cursor.consume("mana")?;
    cursor.enter("effect.add-mana.group.palette");
    let (palette, distribution) = if word_is(cursor, 0, "in") {
        cursor.consume_phrase(&["in", "any", "combination", "of"])?;
        (
            ManaPaletteNode::Types(recognize_mana_type_list(cursor)?),
            ManaGroupDistribution::AnyCombination,
        )
    } else {
        cursor.consume("of")?;
        if word_is(cursor, 0, "different") {
            cursor.consume_phrase(&["different", "colors"])?;
            (
                ManaPaletteNode::Types(five_colors()),
                ManaGroupDistribution::PairwiseDifferent,
            )
        } else if word_is(cursor, 0, "that") {
            cursor.enter("effect.add-mana.group.chosen-color");
            // Only an action of an effect program has an earlier `choose a
            // color` instruction to read; its lowering proves that producer.
            cursor.require(
                super::resolution_choice_in_scope(cursor),
                "an effect program whose `choose a color` binds `that color`",
            )?;
            cursor.consume_phrase(&["that", "color"])?;
            (
                ManaPaletteNode::ResolutionChosenColor,
                ManaGroupDistribution::OneType,
            )
        } else {
            cursor.consume("any")?;
            if other {
                cursor.enter("effect.add-mana.group.other-color");
                cursor.consume("other")?;
            } else if word_is(cursor, 0, "one") {
                cursor.consume("one")?;
            }
            cursor.consume("color")?;
            (
                ManaPaletteNode::Types(five_colors()),
                ManaGroupDistribution::OneType,
            )
        }
    };
    let amount = match written {
        None => {
            cursor.enter("effect.add-mana.group.equal-to");
            cursor.consume_phrase(&["equal", "to"])?;
            // `your devotion to that color` (CR 700.5): the shared devotion
            // reader, whose `that color` this group's own choice binds. A
            // written color is the ordinary numeric expression.
            let chosen_devotion = palette == ManaPaletteNode::ResolutionChosenColor
                && super::devotion_starts(cursor)
                && {
                    let mut trial = cursor.clone();
                    matches!(
                        super::recognize_devotion_colors(&mut trial),
                        Ok(super::DevotionColors::ChosenColor)
                    )
                };
            if chosen_devotion {
                super::recognize_devotion_colors(cursor)?;
                ManaGroupAmount::DevotionToChosenColor
            } else {
                let amount = super::recognize_equal_to_amount_expression(cursor, None)?;
                require_lowered_amount(cursor, "effect.add-mana.group.runtime", &amount)?;
                ManaGroupAmount::Expression(amount)
            }
        }
        Some(amount) => {
            let amount = if super::for_each_count_starts(cursor) {
                cursor.enter("effect.add-mana.group.for-each");
                let count = super::recognize_for_each_count(cursor)?;
                cursor.require_value(
                    super::scale_by_for_each_count(&amount, count),
                    "a positive literal amount before a `for each` count",
                )?
            } else {
                define_postposed_x(cursor, amount)?
            };
            require_lowered_amount(cursor, "effect.add-mana.group.runtime", &amount)?;
            ManaGroupAmount::Expression(amount)
        }
    };
    if distribution == ManaGroupDistribution::PairwiseDifferent {
        cursor.enter("effect.add-mana.group.different-colors");
        cursor.require(
            matches!(
                &amount,
                ManaGroupAmount::Expression(expression)
                    if literal_mana_amount(expression).is_some_and(|n| (2..=5).contains(&n))
            ),
            "two to five mana of different colors",
        )?;
    }
    Ok(ManaGroupNode {
        amount,
        palette,
        distribution,
    })
}

/// `Add GROUP [and GROUP]`: one group, or one group of any one color and a
/// second group of any other color.
fn recognize_constrained_production(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-mana.constrained.action");
    consume_add_head(cursor)?;
    let first = recognize_mana_group(cursor, false)?;
    let mut groups = vec![first];
    let mut distinct_group_types = false;
    if word_is(cursor, 0, "and")
        && group_mana_noun(cursor, 1).is_some_and(|noun| {
            word_is(cursor, noun + 1, "of")
                && word_is(cursor, noun + 2, "any")
                && word_is(cursor, noun + 3, "other")
        })
    {
        cursor.enter("effect.add-mana.constrained.other-group");
        cursor.require(
            groups[0].distribution == ManaGroupDistribution::OneType
                && groups[0].palette == ManaPaletteNode::Types(five_colors()),
            "a first group of any one color before `any other color`",
        )?;
        cursor.consume("and")?;
        groups.push(recognize_mana_group(cursor, true)?);
        distinct_group_types = true;
    }
    Ok(constrained_production(ConstrainedManaNode {
        groups,
        distinct_group_types,
    }))
}

/// The canonical node of a constrained production: a group that is exactly
/// an existing production keeps that production's node (one fixed type is
/// `Counted`; the five colors are the ordinary color choice).
fn constrained_production(node: ConstrainedManaNode) -> AddManaEffectNode {
    if let [group] = node.groups.as_slice()
        && let ManaGroupAmount::Expression(amount) = &group.amount
        && let ManaPaletteNode::Types(types) = &group.palette
    {
        if let [mana_type] = types.as_slice()
            && group.distribution != ManaGroupDistribution::PairwiseDifferent
        {
            let symbol = mana_type.ir_symbol().chars().next().unwrap_or('C');
            return AddManaEffectNode::Counted(AddCountedManaEffectNode {
                symbol,
                amount: amount.clone(),
            });
        }
        if *types == five_colors() {
            let distribution = match group.distribution {
                ManaGroupDistribution::OneType => Some(ManaColorDistribution::OneColor),
                ManaGroupDistribution::AnyCombination => {
                    Some(ManaColorDistribution::AnyCombination)
                }
                ManaGroupDistribution::PairwiseDifferent => None,
            };
            if let Some(distribution) = distribution {
                return match literal_mana_amount(amount) {
                    Some(amount) => AddManaEffectNode::AnyColor(AddAnyColorManaEffectNode {
                        amount,
                        distribution,
                    }),
                    None => AddManaEffectNode::AnyColorAmount(AddAnyColorAmountManaEffectNode {
                        amount: amount.clone(),
                        distribution,
                    }),
                };
            }
        }
    }
    AddManaEffectNode::Constrained(node)
}

/// `{A} or {B} for each COUNT`: each counted unit is one of the listed types,
/// chosen independently (CR 106.1b; `you may add any combination`).
fn alternative_types_for_each(
    cursor: &mut OracleTokenCursor<'_>,
    options: &[ManaCostNode],
    count: NumericExpression,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-mana.for-each.alternatives");
    let mut types = Vec::new();
    for option in options {
        let (symbol, multiplicity) = cursor.require_value(
            option.repeated_mana_symbol(),
            "one whole mana symbol per alternative before a `for each` count",
        )?;
        cursor.require(
            multiplicity == 1,
            "one mana symbol per alternative before a `for each` count",
        )?;
        let mana_type = cursor.require_value(
            ManaTypeNode::from_symbol(&format!("{{{symbol}}}")),
            "a mana type symbol",
        )?;
        cursor.require(
            !types.contains(&mana_type),
            "distinct alternative mana types",
        )?;
        types.push(mana_type);
    }
    Ok(AddManaEffectNode::Constrained(ConstrainedManaNode {
        groups: vec![ManaGroupNode {
            amount: ManaGroupAmount::Expression(count),
            palette: ManaPaletteNode::Types(types),
            distribution: ManaGroupDistribution::AnyCombination,
        }],
        distinct_group_types: false,
    }))
}

/// Dispatches between independent fixed-symbol and unrestricted color-choice
/// mana-production children from the shared token cursor.
fn recognize_add_mana_output(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    cursor.enter("effect.add-mana.dispatch");
    if cursor
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("for"))
    {
        return super::recognize_add_each_color_mana(cursor).map(AddManaEffectNode::EachColor);
    }

    let head = add_head_width(cursor);
    if cursor
        .peek_ahead(head)
        .is_some_and(|raw| raw.starts_with('{') && raw.ends_with('}'))
    {
        let production = recognize_add_fixed_mana_or_choice_effect(cursor)?;
        return recognize_optional_mana_for_each_count(cursor, production);
    }
    if stored_color_production_starts(cursor, head) {
        cursor.enter("effect.add-stored-color-mana.action");
        consume_add_head(cursor)?;
        return recognize_stored_color_production(cursor, Vec::new());
    }
    if amount_of_symbol_starts(cursor, head) {
        return recognize_amount_of_symbol(cursor);
    }
    if prenominal_symbol_amount_starts(cursor, head) {
        return recognize_prenominal_symbol_amount(cursor);
    }
    if constrained_production_starts(cursor, head) {
        return recognize_constrained_production(cursor);
    }
    if object_color_domain_starts(cursor, head) {
        return recognize_object_color_domain(cursor).map(AddManaEffectNode::ScopedColor);
    }
    let (amount, output_domain, distribution) = recognize_add_any_mana_head(cursor, true)?;
    if produced_mana_domain_starts(cursor) {
        return recognize_produced_mana_domain(cursor, amount, output_domain)
            .map(AddManaEffectNode::ScopedColor);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        cursor.enter("effect.add-mana.scoped-domain.distribution");
        cursor.require(
            distribution == ManaColorDistribution::OneColor,
            "a single-color production before a scoped color domain",
        )?;
        return recognize_land_color_domain(cursor, amount, output_domain)
            .map(AddManaEffectNode::ScopedColor);
    }
    cursor.enter("effect.add-mana.output-domain.validation");
    cursor.require(
        output_domain == ManaOutputDomain::Color,
        "a scoped land query after any type",
    )?;
    if let Some(amount) = literal_mana_amount(&amount) {
        return Ok(AddManaEffectNode::AnyColor(AddAnyColorManaEffectNode {
            amount,
            distribution,
        }));
    }
    recognize_expression_amount_any_color(cursor, amount, distribution)
}

/// The object whose colors bound a color choice (`any of OBJECT's colors`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaColorObject {
    /// `this creature's colors`: the ability's own source (for a granted
    /// ability, the permanent that has it, CR 113.1a), read as it is when
    /// the mana is produced.
    Source,
    /// `the exiled card's colors`, `the exiled cards' colors`: the cards a
    /// linked exile of the source exiled (CR 607.2a). Card composition pairs
    /// the reader with exactly one exiling ability of the face.
    LinkedExile,
}

/// The possessive object of a color domain written `offset` tokens ahead,
/// with its width: `this NOUN's` or `the exiled card's` / `the exiled
/// cards'`. Lexical lookahead only.
fn color_object_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(ManaColorObject, usize)> {
    if word_is(cursor, offset, "this")
        && cursor
            .token_slice(
                cursor.position() + offset + 1,
                cursor.position() + offset + 2,
            )
            .first()
            .is_some_and(|token| {
                token.token_type == "possessiveTypeWord"
                    && super::possessive_nominal(&token.raw).is_some()
            })
    {
        return Some((ManaColorObject::Source, 2));
    }
    let linked_card = cursor.peek_ahead(offset + 2).is_some_and(|raw| {
        let raw = raw.replace('\u{2019}', "'").to_ascii_lowercase();
        raw == "card's" || raw == "cards'"
    });
    (word_is(cursor, offset, "the") && word_is(cursor, offset + 1, "exiled") && linked_card)
        .then_some((ManaColorObject::LinkedExile, 3))
}

/// `add AMOUNT mana of any of OBJECT's colors` at the cursor (`head` is the
/// width of the production verb). Lexical lookahead only.
fn object_color_domain_starts(cursor: &OracleTokenCursor<'_>, head: usize) -> bool {
    let Some(noun) = group_mana_noun(cursor, head) else {
        return false;
    };
    word_is(cursor, noun + 1, "of")
        && word_is(cursor, noun + 2, "any")
        && word_is(cursor, noun + 3, "of")
        && color_object_at(cursor, noun + 4)
            .is_some_and(|(_, width)| word_is(cursor, noun + 4 + width, "colors"))
}

/// `Add AMOUNT mana of any of OBJECT's colors` (CR 105.2, 106.5): a choice
/// of one color among the colors of one object, read when the mana is
/// produced. The object is the source (`this creature's`) or the card a
/// linked exile of the source exiled (`the exiled card's`, CR 607.2a). A
/// card an earlier action of the program exiled is no such linked card: its
/// colors have no reader here and the production fails explicitly.
fn recognize_object_color_domain(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddScopedManaEffectNode> {
    cursor.enter("effect.add-object-color-mana.action");
    consume_add_head(cursor)?;
    cursor.enter("effect.add-object-color-mana.amount");
    let amount = recognize_mana_amount(cursor)?;
    let amount = literal_mana_amount(&amount)
        .ok_or_else(|| cursor.fail("a positive literal amount for an object color domain"))?;
    cursor.enter("effect.add-object-color-mana.domain");
    cursor.consume_phrase(&["mana", "of", "any", "of"])?;
    let (object, width) = cursor.require_value(
        color_object_at(cursor, 0),
        "`this NOUN's` or `the exiled card's` before `colors`",
    )?;
    if object == ManaColorObject::LinkedExile {
        cursor.enter("effect.add-object-color-mana.linked-exile");
        let card = super::TargetNominal::Domain(ObjectKind::Card);
        let program_exiled = cursor.binding_environment().is_some_and(|environment| {
            super::participle_producer(environment, super::ActionResultVerb::Exiled, card).is_some()
        });
        cursor.require(
            !program_exiled,
            "the card a linked exile of the source exiled, not a card an earlier action of this program exiled",
        )?;
    }
    cursor.advance_to(cursor.position() + width)?;
    cursor.consume("colors")?;
    Ok(AddScopedManaEffectNode {
        amount,
        domain: ManaChoiceDomain::ObjectColors(object),
    })
}

/// `Add X mana of any one color, where X is EXPR` / `add that much mana of
/// any one color`: the same color-choice production whose amount is a shared
/// numeric expression. A postposed definition right after the production
/// defines its X (CR 107.3); the production is then the only action that
/// definition can bind. The amount must be one the mana runtime evaluates.
fn recognize_expression_amount_any_color(
    cursor: &mut OracleTokenCursor<'_>,
    amount: NumericExpression,
    distribution: ManaColorDistribution,
) -> MachineResult<AddManaEffectNode> {
    let amount = if amount == NumericExpression::Atom(NumericAtom::VariableX)
        && super::where_x_definition_starts(cursor)
    {
        super::recognize_where_x_definition(cursor)?
    } else {
        amount
    };
    require_lowered_amount(cursor, "effect.add-mana.expression-amount.runtime", &amount)?;
    Ok(AddManaEffectNode::AnyColorAmount(
        AddAnyColorAmountManaEffectNode {
            amount,
            distribution,
        },
    ))
}

/// A spending qualifier belongs to this producer, not another executed action.
/// The parent still owns the final terminator and complete ability envelope.
pub(in crate::oracle::canonical) fn recognize_add_mana_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AddManaEffectNode> {
    let production = recognize_add_mana_output(cursor)?;
    super::recognize_mana_result_riders(cursor, production)
}

#[cfg(test)]
#[path = "mana_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mana_connector_boundary_tests.rs"]
mod connector_boundary_tests;

#[cfg(test)]
#[path = "mana_type_reference_tests.rs"]
mod mana_type_reference_tests;
