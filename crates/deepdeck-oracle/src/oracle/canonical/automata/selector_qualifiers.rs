//! Qualifier atoms of the shared object query that are not one printed
//! characteristic read alone (`selector.rs` owns the noun phrase and calls
//! these readers from its postnominal slot).
//!
//! ```text
//! WithQualifier := "with" ( "different" PROPERTY-PLURAL           set constraint
//!                         | "total" PROPERTY N "or" "less"          set constraint
//!                         | "the" EXTREME PROPERTY "among" QUERY POPULATION
//!                         | "equal" PROPERTY                          set constraint
//!                         | MANA-SYMBOL "in" "its" "mana" "cost"
//!                         | "an" PARITY "mana" "value" | PARITY "mana" "values"
//!                         | ABILITY-CLASS
//!                         | ["a"] KEYWORD ["ability" | "abilities"] )
//! PARITY        := "even" | "odd"                          CR 202.3
//! ABILITY-CLASS := "no" "abilities" | "abilities"           CR 113.1
//!                | "a" "mana" "ability" | "mana" "abilities"  CR 605.1
//!                | "an" "activated" "ability" "that" "isn't" "a" "mana" "ability"
//!                | "activated" "abilities" "that" "aren't" "mana" "abilities"
//! DamageHistory := "dealt" "damage" ["by" SOURCE] "this" "turn"
//! Comparative   := "with" ["equal" "or"] ("greater" | "lesser") PROPERTY
//!                  ["than" ANCHOR]                       CR 107.1
//!                | "with" ANCHOR-POSSESSIVE PROPERTY      equal value
//!                | "with" "the" "same" ("name" | "mana" "value") "as" ANCHOR
//! ANCHOR        := "it" | "that" NOUN | "this" NOUN | NAME (a bound object)
//! POPULATION    := "on" "the" "battlefield" | "they" "control"
//!                | "that" "player" "controls" | "you" "control"
//! ```
//!
//! A set constraint describes the chosen set, so it needs a plural head
//! (`cards with different names`); on a single object it fails. A
//! superlative always names its population: `the greatest power` without
//! `among` has no domain to rank in and fails.

use crate::oracle::canonical::automata::{
    AbilityClass, DistinctProperty, EventNumericBinding, Extreme, ExtremumPopulation,
    KeywordAbilityName, ManaCostSymbolClass, NumericAtom, NumericComparisonOperator,
    NumericExpression, NumericObjectProperty, ObjectControllerScope, ObjectKind, ObjectQualifier,
    ObjectStatus, Parity, PermanentEffectReference, SelectorNumericProperty, SelectorPredicate,
    bound_object_numeric_property, bound_object_property_starts, bound_object_reference_starts,
    installed_binding_environment, recognize_bound_object_property,
    recognize_bound_object_reference, recognize_query_numeric_expression,
    recognize_source_reference,
};
use crate::oracle::canonical::{MachineResult, OracleTokenCursor};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, lookup_card_type, lookup_object_domain,
};

use super::{ObjectQueryContext, recognize_object_noun_query, recognize_selector_numeric_property};

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The forms of this module after `with`, at offset 1. Pure lookahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WithQualifierForm {
    Distinct,
    Total,
    /// `with four or more card types among them` (CR 205.2a).
    CardTypesAmong,
    Equal,
    Extremum,
    ManaCostSymbol,
    ManaValueParity,
    AbilityPresence,
    KeywordAbility,
    /// `has an Adventure` (CR 715.1), after the possession verb only.
    Adventure,
}

/// Whether an ability class starts at `offset` after `with`: `no
/// abilities`, `abilities`, `a mana ability`, `mana abilities`, `an
/// activated ability`, `activated abilities`. Pure lookahead; the reader
/// requires the rest of the class.
fn ability_class_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let article = word_at(cursor, offset, "a") || word_at(cursor, offset, "an");
    let noun = offset + usize::from(article);
    (word_at(cursor, offset, "no") && word_at(cursor, offset + 1, "abilities"))
        || (!article && word_at(cursor, offset, "abilities"))
        || ((word_at(cursor, noun, "mana") || word_at(cursor, noun, "activated"))
            && (word_at(cursor, noun + 1, "ability") || word_at(cursor, noun + 1, "abilities")))
}

pub(super) fn with_qualifier_form(cursor: &OracleTokenCursor<'_>) -> Option<WithQualifierForm> {
    if !word_at(cursor, 0, "with") {
        return None;
    }
    qualifier_form_after_preposition(cursor)
}

/// `without` before a qualifier of one object (`without {X} in its mana
/// cost`, `without mana abilities`, `without an even mana value`): the
/// negation of the same atom `with` states. A set constraint (`different`,
/// `total`, `equal`) or a superlative has no per-object negation and is
/// not claimed. Pure lookahead.
pub(super) fn without_qualifier_form(cursor: &OracleTokenCursor<'_>) -> Option<WithQualifierForm> {
    if !word_at(cursor, 0, "without") {
        return None;
    }
    qualifier_form_after_preposition(cursor).filter(|form| {
        matches!(
            form,
            WithQualifierForm::ManaCostSymbol
                | WithQualifierForm::ManaValueParity
                | WithQualifierForm::AbilityPresence
        )
    })
}

/// `has` / `have` before a per-object qualifier (`has an odd mana value`,
/// `has an activated ability`): the possession verb of a relative clause
/// states the same atom `with` states, never a set constraint or a
/// superlative. Pure lookahead.
pub(super) fn possession_qualifier_form(
    cursor: &OracleTokenCursor<'_>,
) -> Option<WithQualifierForm> {
    if !(word_at(cursor, 0, "has") || word_at(cursor, 0, "have")) {
        return None;
    }
    if word_at(cursor, 1, "an") && word_at(cursor, 2, "adventure") {
        return Some(WithQualifierForm::Adventure);
    }
    qualifier_form_after_preposition(cursor).filter(|form| {
        matches!(
            form,
            WithQualifierForm::ManaCostSymbol
                | WithQualifierForm::ManaValueParity
                | WithQualifierForm::AbilityPresence
                | WithQualifierForm::KeywordAbility
        )
    })
}

/// Reads the possession verb and one per-object qualifier (see
/// [`possession_qualifier_form`]).
pub(super) fn recognize_possession_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    form: WithQualifierForm,
) -> MachineResult<SelectorPredicate> {
    let verb = cursor.peek().unwrap_or_default().to_ascii_lowercase();
    recognize_qualifier_after(cursor, &verb, form, false)
}

/// The qualifier form after the preposition at the cursor (`with` or
/// `without`). Pure lookahead.
fn qualifier_form_after_preposition(cursor: &OracleTokenCursor<'_>) -> Option<WithQualifierForm> {
    if word_at(cursor, 1, "different") {
        return Some(WithQualifierForm::Distinct);
    }
    if word_at(cursor, 1, "total") {
        return Some(WithQualifierForm::Total);
    }
    if card_types_among_starts(cursor, 1) {
        return Some(WithQualifierForm::CardTypesAmong);
    }
    // `with equal toughness`; `with equal or lesser power` is the
    // comparative, which its own reader claims first.
    if word_at(cursor, 1, "equal") && !word_at(cursor, 2, "or") && !word_at(cursor, 2, "to") {
        return Some(WithQualifierForm::Equal);
    }
    if word_at(cursor, 1, "the") && cursor.peek_ahead(2).and_then(Extreme::from_word).is_some() {
        return Some(WithQualifierForm::Extremum);
    }
    let symbol = cursor
        .token_slice(cursor.position() + 1, cursor.position() + 2)
        .first()
        .is_some_and(|token| mana_symbol_class(&token.raw).is_some());
    if symbol && word_at(cursor, 2, "in") {
        return Some(WithQualifierForm::ManaCostSymbol);
    }
    let parity_offset = if word_at(cursor, 1, "an") { 2 } else { 1 };
    if cursor
        .peek_ahead(parity_offset)
        .and_then(Parity::from_word)
        .is_some()
        && word_at(cursor, parity_offset + 1, "mana")
    {
        return Some(WithQualifierForm::ManaValueParity);
    }
    if ability_class_starts(cursor, 1) {
        return Some(WithQualifierForm::AbilityPresence);
    }
    let keyword_offset = if word_at(cursor, 1, "a") || word_at(cursor, 1, "an") {
        2
    } else {
        1
    };
    if cursor
        .peek_ahead(keyword_offset)
        .and_then(KeywordAbilityName::from_oracle_word)
        .is_some()
    {
        return Some(WithQualifierForm::KeywordAbility);
    }
    None
}

/// `N or more card types among them` at `offset`: a lower bound on the
/// distinct card types of the chosen set. Pure lookahead.
fn card_types_among_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor
        .peek_ahead(offset)
        .and_then(crate::oracle::canonical::numeric::parse_number_word)
        .is_some()
        && ["or", "more", "card", "types", "among", "them"]
            .iter()
            .enumerate()
            .all(|(index, word)| word_at(cursor, offset + 1 + index, word))
}

/// A plural noun naming permanents (`planeswalkers`, `permanents`), which
/// may continue a superlative's population after `and`/`or`.
fn population_noun_starts(raw: &str) -> bool {
    lookup_card_type(raw, AcceptedForms::SingularOrPlural).is_some()
        || lookup_object_domain(raw, AcceptedForms::SingularOrPlural).is_some()
}

fn mana_symbol_class(raw: &str) -> Option<ManaCostSymbolClass> {
    raw.eq_ignore_ascii_case("{x}")
        .then_some(ManaCostSymbolClass::VariableX)
}

/// Reads one qualifier of this module, `with` included. `plural_head` is
/// whether the qualified noun is plural: a set constraint needs one.
pub(super) fn recognize_with_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    form: WithQualifierForm,
    plural_head: bool,
) -> MachineResult<SelectorPredicate> {
    recognize_qualifier_after(cursor, "with", form, plural_head)
}

/// Reads `without` and one per-object qualifier (see
/// [`without_qualifier_form`]) as the negation of that qualifier.
pub(super) fn recognize_without_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    form: WithQualifierForm,
) -> MachineResult<SelectorPredicate> {
    let qualifier = recognize_qualifier_after(cursor, "without", form, false)?;
    Ok(SelectorPredicate::Not(Box::new(qualifier)))
}

/// One qualifier of this module after its preposition.
fn recognize_qualifier_after(
    cursor: &mut OracleTokenCursor<'_>,
    preposition: &str,
    form: WithQualifierForm,
    plural_head: bool,
) -> MachineResult<SelectorPredicate> {
    cursor.enter("selector.with-qualifier.relation");
    cursor.consume(preposition)?;
    let qualifier = match form {
        WithQualifierForm::Distinct
        | WithQualifierForm::Total
        | WithQualifierForm::CardTypesAmong => {
            // `with different mana values and total mana value 6 or less`:
            // set constraints coordinated by `and` constrain one selection.
            let mut constraints = vec![SelectorPredicate::Qualifier(recognize_set_constraint(
                cursor,
                form,
                plural_head,
            )?)];
            while word_at(cursor, 0, "and")
                && (word_at(cursor, 1, "different") || word_at(cursor, 1, "total"))
            {
                cursor.enter("selector.set-constraint.conjunction");
                cursor.consume("and")?;
                let next = if word_at(cursor, 0, "different") {
                    WithQualifierForm::Distinct
                } else {
                    WithQualifierForm::Total
                };
                constraints.push(SelectorPredicate::Qualifier(recognize_set_constraint(
                    cursor,
                    next,
                    plural_head,
                )?));
            }
            return Ok(match constraints.len() {
                1 => constraints.pop().expect("one set constraint"),
                _ => SelectorPredicate::Intersection(constraints),
            });
        }
        WithQualifierForm::Equal => {
            cursor.enter("selector.set-constraint.equal.head");
            cursor.require(
                plural_head,
                "a plural object head for a constraint over the chosen set",
            )?;
            cursor.consume("equal")?;
            cursor.enter("selector.set-constraint.equal.property");
            ObjectQualifier::EqualValues(recognize_selector_numeric_property(cursor)?)
        }
        WithQualifierForm::ManaValueParity => recognize_mana_value_parity(cursor)?,
        WithQualifierForm::AbilityPresence => return recognize_ability_class(cursor),
        WithQualifierForm::Adventure => {
            cursor.enter("selector.adventure.noun");
            cursor.consume_phrase(&["an", "adventure"])?;
            ObjectQualifier::HasAdventure
        }
        WithQualifierForm::Extremum => {
            let (qualifier, inherited) = recognize_extremum(cursor)?;
            // A reader that cannot give the candidate the population's
            // controller relation refuses the bound population.
            cursor.require(
                inherited.is_none(),
                "a superlative population whose controller the candidate's query can inherit",
            )?;
            qualifier
        }
        WithQualifierForm::ManaCostSymbol => {
            cursor.enter("selector.mana-cost-symbol.symbol");
            let raw = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a mana symbol"))?
                .to_string();
            let class = mana_symbol_class(&raw)
                .ok_or_else(|| cursor.fail("a supported mana symbol class (`{X}`)"))?;
            cursor.advance_to(cursor.position() + 1)?;
            cursor.enter("selector.mana-cost-symbol.location");
            // `spells with {X} in their mana costs`: the plural possessive
            // of a plural head names each object's own cost (CR 202.1).
            if word_at(cursor, 1, "their") {
                cursor.consume_phrase(&["in", "their", "mana", "costs"])?;
            } else {
                cursor.consume_phrase(&["in", "its", "mana", "cost"])?;
            }
            ObjectQualifier::ManaCostSymbol(class)
        }
        WithQualifierForm::KeywordAbility => {
            cursor.enter("selector.keyword-ability.determiner");
            let article = word_at(cursor, 0, "a") || word_at(cursor, 0, "an");
            if article {
                let raw = cursor.peek().expect("checked article").to_string();
                cursor.consume(&raw)?;
            }
            cursor.enter("selector.keyword-ability.keyword");
            let raw = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a keyword ability"))?
                .to_string();
            let keyword = KeywordAbilityName::from_oracle_word(&raw)
                .ok_or_else(|| cursor.fail("a keyword ability"))?;
            cursor.advance_to(cursor.position() + 1)?;
            // `a cycling ability` / `cycling abilities`: the noun agrees with
            // the article; a bare keyword names the ability itself.
            cursor.enter("selector.keyword-ability.noun");
            if article {
                cursor.consume("ability")?;
            } else if word_at(cursor, 0, "abilities") {
                cursor.consume("abilities")?;
            }
            ObjectQualifier::KeywordAbility(keyword)
        }
    };
    Ok(SelectorPredicate::Qualifier(qualifier))
}

/// `an even mana value` / `odd mana values` (after `with`): the article
/// and the noun's number agree.
fn recognize_mana_value_parity(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectQualifier> {
    cursor.enter("selector.mana-value-parity.determiner");
    let article = word_at(cursor, 0, "an");
    if article {
        cursor.consume("an")?;
    }
    cursor.enter("selector.mana-value-parity.parity");
    let parity = cursor
        .peek()
        .and_then(Parity::from_word)
        .ok_or_else(|| cursor.fail("`even` or `odd`"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("selector.mana-value-parity.property");
    cursor.consume("mana")?;
    cursor.consume(if article { "value" } else { "values" })?;
    Ok(ObjectQualifier::ManaValueParity(parity))
}

/// An ability class after `with` (CR 113.1). `no abilities` negates the
/// presence of any ability. An activated ability is read only with its
/// `that isn't a mana ability` restriction: a bare `activated ability`
/// includes the activated mana abilities (CR 605.1a), which no single
/// runtime class names, and fails here.
fn recognize_ability_class(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<SelectorPredicate> {
    cursor.enter("selector.ability-class.determiner");
    if word_at(cursor, 0, "no") {
        cursor.consume_phrase(&["no", "abilities"])?;
        return Ok(SelectorPredicate::Not(Box::new(
            SelectorPredicate::Qualifier(ObjectQualifier::AbilityPresence(AbilityClass::Any)),
        )));
    }
    let article = word_at(cursor, 0, "a") || word_at(cursor, 0, "an");
    if article {
        let raw = cursor.peek().expect("checked article").to_string();
        cursor.consume(&raw)?;
    }
    cursor.enter("selector.ability-class.class");
    let noun = if article { "ability" } else { "abilities" };
    let class = if word_at(cursor, 0, "mana") {
        cursor.consume_phrase(&["mana", noun])?;
        AbilityClass::Mana
    } else if word_at(cursor, 0, "activated") {
        cursor.consume_phrase(&["activated", noun])?;
        cursor.enter("selector.ability-class.non-mana-restriction");
        if article {
            cursor.consume_phrase(&["that", "isn't", "a", "mana", "ability"])?;
        } else {
            cursor.consume_phrase(&["that", "aren't", "mana", "abilities"])?;
        }
        AbilityClass::NonManaActivated
    } else if !article {
        cursor.consume("abilities")?;
        AbilityClass::Any
    } else {
        return Err(cursor.fail("`mana ability` or `activated ability`"));
    };
    Ok(SelectorPredicate::Qualifier(
        ObjectQualifier::AbilityPresence(class),
    ))
}

/// `with` and one set constraint after a card query's origin zone; `None`
/// when no set constraint starts at the cursor. Pure lookahead on `None`.
pub(super) fn recognize_trailing_set_constraint(
    cursor: &mut OracleTokenCursor<'_>,
    plural_head: bool,
) -> MachineResult<Option<ObjectQualifier>> {
    let Some(
        form @ (WithQualifierForm::Distinct
        | WithQualifierForm::Total
        | WithQualifierForm::CardTypesAmong),
    ) = with_qualifier_form(cursor)
    else {
        return Ok(None);
    };
    cursor.enter("selector.set-constraint.trailing");
    cursor.consume("with")?;
    recognize_set_constraint(cursor, form, plural_head).map(Some)
}

/// One set constraint after `with` (or after its coordinating `and`).
fn recognize_set_constraint(
    cursor: &mut OracleTokenCursor<'_>,
    form: WithQualifierForm,
    plural_head: bool,
) -> MachineResult<ObjectQualifier> {
    Ok(match form {
        WithQualifierForm::Distinct => {
            cursor.enter("selector.set-constraint.distinct.head");
            cursor.require(
                plural_head,
                "a plural object head for a constraint over the chosen set",
            )?;
            cursor.consume("different")?;
            cursor.enter("selector.set-constraint.distinct.property");
            ObjectQualifier::DistinctValues(recognize_distinct_property(cursor)?)
        }
        WithQualifierForm::Total => {
            cursor.enter("selector.set-constraint.total.head");
            cursor.require(
                plural_head,
                "a plural object head for a constraint over the chosen set",
            )?;
            cursor.consume("total")?;
            cursor.enter("selector.set-constraint.total.property");
            let property = recognize_selector_numeric_property(cursor)?;
            // `total power and toughness` sums two properties of one object:
            // another grammar, not a set aggregate.
            cursor.require(
                !word_at(cursor, 0, "and"),
                "one property summed over the chosen set",
            )?;
            cursor.enter("selector.set-constraint.total.bound");
            let bound = recognize_query_numeric_expression(cursor)?;
            cursor.require(
                matches!(
                    bound,
                    NumericExpression::Atom(NumericAtom::Integer(_) | NumericAtom::VariableX)
                ),
                "a literal or declared-X total",
            )?;
            // The direction word is the bound's comparison over the set:
            // `or less|fewer` an upper bound, `or greater|more` a lower one
            // (`with total power 12 or greater`, CR 107.1).
            cursor.enter("selector.set-constraint.total.direction");
            cursor.consume("or")?;
            let direction = cursor
                .peek()
                .and_then(TotalDirection::from_word)
                .ok_or_else(|| cursor.fail("`or less` or `or greater` after the total"))?;
            let word = cursor.peek().expect("checked direction").to_string();
            cursor.consume(&word)?;
            match direction {
                TotalDirection::AtMost => ObjectQualifier::TotalAtMost {
                    property,
                    maximum: Box::new(bound),
                },
                TotalDirection::AtLeast => ObjectQualifier::TotalAtLeast {
                    property,
                    minimum: Box::new(bound),
                },
            }
        }
        WithQualifierForm::CardTypesAmong => {
            // `with four or more card types among them` (CR 205.2a): the
            // chosen cards together have at least N distinct card types.
            cursor.enter("selector.set-constraint.card-types.head");
            cursor.require(
                plural_head,
                "a plural object head for a constraint over the chosen set",
            )?;
            let minimum = cursor
                .peek()
                .and_then(crate::oracle::canonical::numeric::parse_number_word)
                .filter(|minimum| *minimum > 0)
                .ok_or_else(|| cursor.fail("a positive number of card types"))?;
            let word = cursor.peek().expect("checked number").to_string();
            cursor.consume(&word)?;
            cursor.enter("selector.set-constraint.card-types.bound");
            cursor.consume_phrase(&["or", "more", "card", "types", "among", "them"])?;
            ObjectQualifier::DistinctCardTypesAtLeast(minimum)
        }
        _ => return Err(cursor.fail("a set constraint (`different`, `total`)")),
    })
}

/// The comparison a set total states against its bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TotalDirection {
    /// `N or less|fewer`.
    AtMost,
    /// `N or greater|more`.
    AtLeast,
}

impl TotalDirection {
    fn from_word(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("less") || raw.eq_ignore_ascii_case("fewer") {
            Some(Self::AtMost)
        } else if raw.eq_ignore_ascii_case("greater") || raw.eq_ignore_ascii_case("more") {
            Some(Self::AtLeast)
        } else {
            None
        }
    }
}

fn recognize_distinct_property(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DistinctProperty> {
    let property = if word_at(cursor, 0, "names") {
        cursor.consume("names")?;
        DistinctProperty::Name
    } else if word_at(cursor, 0, "powers") {
        cursor.consume("powers")?;
        DistinctProperty::Power
    } else if word_at(cursor, 0, "mana") && word_at(cursor, 1, "values") {
        cursor.consume_phrase(&["mana", "values"])?;
        DistinctProperty::ManaValue
    } else {
        return Err(cursor.fail("`names`, `powers` or `mana values`"));
    };
    Ok(property)
}

/// `with the greatest|least PROPERTY among POPULATION` for an object query
/// that keeps its own player relations. A superlative ranks a candidate
/// within the population, so the candidate is a member of it: a population
/// controlled by a bound player (`among creatures that player controls`)
/// returns that controller relation for the candidate's query to inherit.
pub(super) fn recognize_extremum_with_relation(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(SelectorPredicate, Option<super::ReadRelation>)> {
    cursor.enter("selector.with-qualifier.relation");
    cursor.consume("with")?;
    let (qualifier, inherited) = recognize_extremum(cursor)?;
    Ok((SelectorPredicate::Qualifier(qualifier), inherited))
}

/// The binding environment the population of a superlative reads: the
/// program's declared players (and the event player they would compete with)
/// are removed, so the population's `they control` keeps the candidate
/// controller reading it always had. Returns the installed environment, which
/// the caller restores (`Some(previous)`); `None` when nothing was shadowed.
/// The acting player of a distributive action is not a declaration and stays.
fn shadow_declared_players(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<Option<std::sync::Arc<crate::oracle::canonical::automata::BindingEnvironment>>> {
    let environment = installed_binding_environment(cursor);
    if environment.acting_player
        || (environment.player.is_none() && environment.player_target.is_none())
    {
        return None;
    }
    let mut shadow = environment;
    shadow.player = None;
    shadow.player_target = None;
    shadow.frame.event_player = false;
    Some(cursor.replace_binding_environment(Some(std::sync::Arc::new(shadow))))
}

/// The coordinated nouns of a superlative's population and the controller
/// relation it states: the objects ranked, the written controller, and the
/// relation itself for a candidate that inherits it.
fn read_extremum_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(
    Vec<SelectorPredicate>,
    Option<ObjectControllerScope>,
    Option<super::ReadRelation>,
)> {
    let mut branches = Vec::new();
    loop {
        cursor.enter("selector.superlative.population");
        let recognized = recognize_object_noun_query(cursor, ObjectQueryContext::ORDINARY)?;
        let population_relation = recognized.relations.controller.clone();
        let query = recognized.into_object_query(cursor)?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent)
                && query.predicate.has_nominal_head(),
            "a population of battlefield permanents named by a noun",
        )?;
        branches.push(query.predicate);
        // `creatures and planeswalkers they control`: a population names
        // the union of its coordinated nouns.
        if query.controller.is_none()
            && (word_at(cursor, 0, "and") || word_at(cursor, 0, "or"))
            && cursor.peek_ahead(1).is_some_and(population_noun_starts)
        {
            let connector = cursor.peek().expect("checked connector").to_string();
            cursor.consume(&connector)?;
            continue;
        }
        return Ok((branches, query.controller, population_relation));
    }
}

/// `the greatest|least PROPERTY among QUERY POPULATION` (after `with`).
/// The returned relation is the population's controller when it names a
/// bound player other than the acting player (`that player controls`): the
/// candidate must also be controlled by that player, which the extremum's
/// candidate-controller population alone does not state when someone else
/// chooses (CR 608.2c).
fn recognize_extremum(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ObjectQualifier, Option<super::ReadRelation>)> {
    cursor.enter("selector.superlative.extreme");
    cursor.consume("the")?;
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("`greatest` or `least`"))?
        .to_string();
    let extreme = Extreme::from_word(&raw).ok_or_else(|| cursor.fail("`greatest` or `least`"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("selector.superlative.property");
    let property = recognize_selector_numeric_property(cursor)?;
    // A superlative ranks within a stated population; without `among` it
    // has no domain.
    cursor.enter("selector.superlative.domain");
    cursor.consume("among")?;
    // The population's own `they control` names the candidate's controller,
    // not a player the program declared: the declared players are shadowed
    // while the population is read (`Target player sacrifices a creature
    // with the greatest power among creatures they control`).
    let shadowed = shadow_declared_players(cursor);
    let population = read_extremum_population(cursor);
    if let Some(previous) = shadowed {
        cursor.replace_binding_environment(previous);
    }
    let (mut branches, controller, population_relation) = population?;
    cursor.enter("selector.superlative.population-relation");
    let mut inherited = None;
    let population = match controller {
        Some(ObjectControllerScope::AbilityController) => ExtremumPopulation::AbilityController,
        // `that player controls`: the population is the bound player's
        // permanents. The candidate is one of them, so it inherits the
        // same controller relation; ranked within its controller's
        // permanents, it is then ranked within that player's.
        Some(ObjectControllerScope::EventPlayer) => {
            inherited = Some(
                population_relation
                    .ok_or_else(|| cursor.fail("the population's written controller relation"))?,
            );
            ExtremumPopulation::CandidateController
        }
        // `each opponent sacrifices a creature with the greatest mana value
        // among creatures they control`, `for each opponent, choose a
        // creature with the greatest power among creatures that player
        // controls`: the distributive player's permanents. The candidate
        // inherits that relation too; the acting player need not be the
        // one who chooses.
        Some(ObjectControllerScope::Player(super::RelatedPlayer::Bound(
            crate::oracle::canonical::BoundPlayerReference::ActingPlayer,
        ))) => {
            inherited = Some(
                population_relation
                    .ok_or_else(|| cursor.fail("the population's written controller relation"))?,
            );
            ExtremumPopulation::CandidateController
        }
        Some(_) => {
            return Err(cursor.fail(
                "a superlative population on the battlefield or of the candidate's controller",
            ));
        }
        None if word_at(cursor, 0, "they") && word_at(cursor, 1, "control") => {
            cursor.consume_phrase(&["they", "control"])?;
            ExtremumPopulation::CandidateController
        }
        None if word_at(cursor, 0, "on")
            && word_at(cursor, 1, "the")
            && word_at(cursor, 2, "battlefield") =>
        {
            cursor.consume_phrase(&["on", "the", "battlefield"])?;
            ExtremumPopulation::Battlefield
        }
        None => {
            return Err(cursor.fail(
                "`on the battlefield`, `they control` or `you control` naming the population",
            ));
        }
    };
    let among = match branches.len() {
        1 => branches.pop().expect("one population branch"),
        _ => SelectorPredicate::Union(branches),
    };
    Ok((
        ObjectQualifier::Extremum {
            property,
            extreme,
            among: Box::new(among),
            population,
        },
        inherited,
    ))
}

/// The comparative forms of `with` (`with greater power`, `with equal or
/// lesser mana value than that creature`, `with that spell's mana value`,
/// `with the same name as that creature`). Pure lookahead: a keyword
/// (`with flying`) or a counter is never one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ComparativeForm {
    /// `with [equal or] greater|lesser PROPERTY [than ANCHOR]`.
    Ordered,
    /// `with ANCHOR's PROPERTY`: the candidate's property equals it.
    Possessive,
    /// `with the same name|mana value as ANCHOR`.
    SameCharacteristic,
    /// `with a different name|mana value than ANCHOR`.
    DifferentCharacteristic,
    /// `with the same name|mana value`: the anchor is elided and is the
    /// implicit comparison object (`implicit_comparison_anchor`).
    ElidedSameCharacteristic,
    /// `with mana value 2 or 3`, `with mana value 4, 5, or 6`, `with power
    /// 1 or 2`: the candidate's property equals one of the literal values of
    /// a closed `or` series (CR 202.3), a disjunction of the shared equality
    /// comparison.
    LiteralAlternatives,
}

/// A nonnegative integer literal written in digits.
fn integer_literal_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<i64> {
    let raw = cursor.peek_ahead(offset)?;
    (!raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| raw.parse().ok())
        .flatten()
}

/// The width of the numeric property word(s) at `offset` (`mana value`,
/// `power`, `toughness`), if one starts there. Lexical lookahead only.
fn literal_property_width_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word_at(cursor, offset, "mana") && word_at(cursor, offset + 1, "value") {
        Some(2)
    } else if word_at(cursor, offset, "power") || word_at(cursor, offset, "toughness") {
        Some(1)
    } else {
        None
    }
}

/// The width of a closed series of integer literals at `offset`:
///
/// ```text
/// Series := N ("," N)* [","] ("or" | "and/or") N (("or" | "and/or") N)*
/// ```
///
/// (`2 or 3`, `4, 5, or 6`, `1, 2 or 3`). The series must be closed by its
/// connector: a comma run without one (`4, 5,`) is no series, and the word
/// after the last literal must not be a postfix direction (`2 or less`,
/// `4 or greater` are thresholds of the shared comparison). Lexical
/// lookahead only.
fn literal_series_width_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    integer_literal_at(cursor, offset)?;
    let mut at = offset + 1;
    let closing = |at: usize| {
        (word_at(cursor, at, "or") || word_at(cursor, at, "and/or"))
            && integer_literal_at(cursor, at + 1).is_some()
    };
    loop {
        if closing(at) {
            at += 2;
            break;
        }
        if cursor.peek_ahead(at) == Some(",") && closing(at + 1) {
            at += 3;
            break;
        }
        if cursor.peek_ahead(at) == Some(",") && integer_literal_at(cursor, at + 1).is_some() {
            at += 2;
            continue;
        }
        return None;
    }
    // `2 or 3 or 4`: a repeated connector continues the closed series.
    while closing(at) {
        at += 2;
    }
    (!["less", "greater", "more", "fewer"]
        .iter()
        .any(|direction| word_at(cursor, at, direction)))
    .then_some(at - offset)
}

/// `PROPERTY N or M` / `PROPERTY N, M, or K` at `offset` (after `with`),
/// where the series is closed and is not a threshold (see
/// [`literal_series_width_at`]). The compared property passes the
/// consumer's property admission like any candidate comparison.
fn literal_alternatives_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    literal_property_width_at(cursor, offset)
        .is_some_and(|width| literal_series_width_at(cursor, offset + width).is_some())
}

/// Width of `[equal or] greater|lesser` at `offset` and the operator it
/// states for the candidate against its anchor.
fn comparative_operator_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, NumericComparisonOperator)> {
    let inclusive = word_at(cursor, offset, "equal") && word_at(cursor, offset + 1, "or");
    let at = if inclusive { offset + 2 } else { offset };
    let operator = match (
        cursor.peek_ahead(at)?.to_ascii_lowercase().as_str(),
        inclusive,
    ) {
        ("greater", false) => NumericComparisonOperator::GreaterThan,
        ("lesser", false) => NumericComparisonOperator::LessThan,
        ("greater", true) => NumericComparisonOperator::GreaterThanOrEqual,
        ("lesser", true) => NumericComparisonOperator::LessThanOrEqual,
        _ => return None,
    };
    Some((at + 1 - offset, operator))
}

pub(super) fn comparative_with_form(cursor: &OracleTokenCursor<'_>) -> Option<ComparativeForm> {
    if !word_at(cursor, 0, "with") {
        return None;
    }
    if literal_alternatives_at(cursor, 1) {
        return Some(ComparativeForm::LiteralAlternatives);
    }
    if let Some((width, _)) = comparative_operator_at(cursor, 1)
        && super::numeric_property_starts_at(cursor, 1 + width)
    {
        return Some(ComparativeForm::Ordered);
    }
    if super::super::same_characteristic_at(cursor, 1).is_some() {
        return Some(ComparativeForm::SameCharacteristic);
    }
    if super::super::different_characteristic_at(cursor, 1).is_some() {
        return Some(ComparativeForm::DifferentCharacteristic);
    }
    if super::super::elided_same_characteristic_at(cursor, 1).is_some() {
        return Some(ComparativeForm::ElidedSameCharacteristic);
    }
    let mut lookahead = cursor.clone();
    (lookahead.consume("with").is_ok() && bound_object_property_starts(&lookahead))
        .then_some(ComparativeForm::Possessive)
}

/// The object an anchorless comparative compares with (`creatures with
/// greater power`): the subject of the clause being read, else the
/// singular antecedent `it` would name, else the event's subject. Nothing
/// is guessed: without one of them the comparative has no anchor and fails.
fn implicit_comparison_anchor(cursor: &OracleTokenCursor<'_>) -> Option<PermanentEffectReference> {
    let environment = installed_binding_environment(cursor);
    environment
        .subject
        .or_else(|| environment.object.as_ref().map(|object| object.reference))
        .or_else(|| {
            environment
                .frame
                .event_object
                .as_ref()
                .filter(|slot| slot.subject)
                .map(|slot| slot.reference)
        })
}

/// The property of `expression` when it reads one property of one object.
fn read_property(expression: &NumericExpression) -> Option<SelectorNumericProperty> {
    match expression {
        NumericExpression::BoundObjectProperty { property, .. }
        | NumericExpression::QualifiedTargetProperty { property, .. } => Some(*property),
        NumericExpression::ObjectProperty { property, .. } => Some(match property {
            NumericObjectProperty::Power => SelectorNumericProperty::Power,
            NumericObjectProperty::Toughness => SelectorNumericProperty::Toughness,
            NumericObjectProperty::ManaValue => SelectorNumericProperty::ManaValue,
        }),
        NumericExpression::PowerOf(_) => Some(SelectorNumericProperty::Power),
        NumericExpression::ManaValueOf(_)
        | NumericExpression::EventValue(EventNumericBinding::CastSpellManaValue) => {
            Some(SelectorNumericProperty::ManaValue)
        }
        _ => None,
    }
}

/// Reads one comparative qualifier, `with` included, into the shared
/// candidate comparison (CR 107.1) or the shared characteristic relation.
/// The compared operand is the anchor's property; the consumer's admission
/// decides whether it can evaluate it, as for every candidate comparison.
pub(super) fn recognize_comparative_with(
    cursor: &mut OracleTokenCursor<'_>,
    form: ComparativeForm,
    admission: super::ComparisonRhsAdmission,
) -> MachineResult<SelectorPredicate> {
    cursor.enter("selector.comparative.relation");
    cursor.consume("with")?;
    let (property, operator, right) = match form {
        ComparativeForm::SameCharacteristic => {
            return super::super::recognize_same_characteristic_relation(cursor);
        }
        ComparativeForm::DifferentCharacteristic => {
            return super::super::recognize_different_characteristic_relation(cursor);
        }
        ComparativeForm::ElidedSameCharacteristic => {
            // The elided anchor is the one object the comparison can name
            // at resolution: a declared target or a bound object.
            cursor.enter("selector.comparative.elided-anchor");
            let anchor = cursor.require_value(
                implicit_comparison_anchor(cursor).filter(|anchor| {
                    matches!(
                        anchor,
                        PermanentEffectReference::Target(_)
                            | PermanentEffectReference::TargetSet(_)
                    ) || crate::oracle::canonical::effects::bound_permanent_reference_value(
                        *anchor,
                        &[],
                    )
                    .is_some()
                }),
                "a bound object the elided `the same name` compares with",
            )?;
            return super::super::recognize_elided_same_characteristic_relation(cursor, anchor);
        }
        ComparativeForm::LiteralAlternatives => {
            return recognize_literal_alternatives(cursor, admission);
        }
        ComparativeForm::Possessive => {
            cursor.enter("selector.comparative.possessive");
            let environment = installed_binding_environment(cursor);
            let right = recognize_bound_object_property(cursor, &environment)?;
            let property = cursor.require_value(
                read_property(&right),
                "one property (power, toughness, mana value) of one bound object",
            )?;
            (property, NumericComparisonOperator::Equal, right)
        }
        ComparativeForm::Ordered => {
            cursor.enter("selector.comparative.operator");
            let (width, operator) = cursor.require_value(
                comparative_operator_at(cursor, 0),
                "`greater`, `lesser`, `equal or greater` or `equal or lesser`",
            )?;
            for _ in 0..width {
                let raw = cursor.peek().unwrap_or_default().to_string();
                cursor.consume(&raw)?;
            }
            cursor.enter("selector.comparative.property");
            let property = recognize_selector_numeric_property(cursor)?;
            cursor.enter("selector.comparative.anchor");
            let anchor = if word_at(cursor, 0, "than") {
                cursor.consume("than")?;
                if bound_object_reference_starts(cursor) {
                    let environment = installed_binding_environment(cursor);
                    recognize_bound_object_reference(cursor, &environment)?
                } else {
                    let names = cursor.source_names().to_vec();
                    PermanentEffectReference::Source(recognize_source_reference(
                        cursor, &names, None,
                    )?)
                }
            } else {
                cursor.require_value(
                    implicit_comparison_anchor(cursor),
                    "an anchor for the comparison: `than NOUN`, or a clause subject or antecedent it compares with",
                )?
            };
            let right = bound_object_numeric_property(
                anchor,
                property,
                SelectorPredicate::ObjectKind(ObjectKind::Permanent),
            )
            .map_err(|expected| cursor.fail(expected))?;
            (property, operator, right)
        }
    };
    cursor.enter("selector.numeric-comparison.property-context");
    cursor.require(
        admission.admits_property(property),
        "mana value as the proved candidate property for this resolution-card query",
    )?;
    cursor.enter("selector.numeric-comparison.rhs-context");
    cursor.require(
        admission.admits(&right),
        "a query expression supported by this consumer's explicit numeric/source context",
    )?;
    Ok(SelectorPredicate::NumericComparison {
        left: property,
        operator,
        right: Box::new(right),
    })
}

/// `PROPERTY N or M` / `PROPERTY N, M, or K` after `with`: one equality
/// comparison per literal, joined as a union (CR 107.1, 202.3: the
/// candidate's value is one of them). Each operand is a literal, which every
/// consumer admits; the compared property still passes the consumer's
/// property admission. The comma run is read only when its connector closes
/// it (`literal_series_width_at`); `mana value 4, 5,` fails here.
fn recognize_literal_alternatives(
    cursor: &mut OracleTokenCursor<'_>,
    admission: super::ComparisonRhsAdmission,
) -> MachineResult<SelectorPredicate> {
    cursor.enter("selector.comparative.literal-alternatives.property");
    let property = recognize_selector_numeric_property(cursor)?;
    cursor.enter("selector.comparative.literal-alternatives.series");
    let width = cursor.require_value(
        literal_series_width_at(cursor, 0),
        "a series of integer literals closed by `or` (`2 or 3`, `4, 5, or 6`)",
    )?;
    let end = cursor.position() + width;
    let mut values = Vec::new();
    while cursor.position() < end {
        cursor.enter("selector.comparative.literal-alternatives.value");
        if let Some(value) = integer_literal_at(cursor, 0) {
            cursor.advance_to(cursor.position() + 1)?;
            cursor.require(!values.contains(&value), "distinct literal alternatives")?;
            values.push(value);
            continue;
        }
        // A separator of the closed series: `,`, `or` or `and/or`.
        let separator = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&separator)?;
    }
    cursor.enter("selector.comparative.literal-alternatives.direction");
    cursor.require(values.len() >= 2, "two or more literal alternatives")?;
    cursor.enter("selector.numeric-comparison.property-context");
    cursor.require(
        admission.admits_property(property),
        "a candidate property this consumer evaluates",
    )?;
    Ok(SelectorPredicate::Union(
        values
            .into_iter()
            .map(|value| SelectorPredicate::NumericComparison {
                left: property,
                operator: NumericComparisonOperator::Equal,
                right: Box::new(NumericExpression::Atom(NumericAtom::Integer(value))),
            })
            .collect(),
    ))
}

impl super::RecognizedObjectQuery {
    /// `other` before a set related to one bound object other than the
    /// source (`all other creatures with the same name as that creature`)
    /// names that object: the anchor's exclusion joins both the plain and
    /// the ownership-composed predicates, and the source exclusion that
    /// remains is returned (`relative_clause::rebase_other_onto_relation_anchor`).
    pub(in crate::oracle::canonical) fn rebase_other_onto_relation_anchor(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        exclude_source: bool,
    ) -> MachineResult<bool> {
        if let Some(owned) = self.owned_predicate.as_mut() {
            super::super::rebase_other_onto_relation_anchor(cursor, owned, exclude_source)?;
        }
        super::super::rebase_other_onto_relation_anchor(cursor, &mut self.predicate, exclude_source)
    }
}

/// `dealt damage [by SOURCE] this turn` after an object noun. Pure
/// lookahead: the participle is claimed only when the whole phrase reads.
pub(super) fn damage_history_participle_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !(word_at(cursor, 0, "dealt") && word_at(cursor, 1, "damage")) {
        return false;
    }
    let mut trial = cursor.clone();
    recognize_damage_history_participle(&mut trial).is_ok()
}

/// `dealt damage this turn` (CR 120.1: the permanent was dealt damage this
/// turn) or `dealt damage by SOURCE this turn`, where SOURCE is the ability
/// source (`this creature`, its name).
pub(super) fn recognize_damage_history_participle(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<SelectorPredicate> {
    cursor.enter("selector.damage-history.participle");
    cursor.consume_phrase(&["dealt", "damage"])?;
    let predicate = if word_at(cursor, 0, "by") {
        cursor.enter("selector.damage-history.source");
        cursor.consume("by")?;
        let names = cursor.source_names().to_vec();
        recognize_source_reference(cursor, &names, None)?;
        SelectorPredicate::Qualifier(ObjectQualifier::DamagedBySourceThisTurn)
    } else {
        SelectorPredicate::Status(ObjectStatus::WasDealtDamageThisTurn)
    };
    cursor.enter("selector.damage-history.window");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(predicate)
}
