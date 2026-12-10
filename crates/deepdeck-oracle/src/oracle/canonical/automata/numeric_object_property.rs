use crate::oracle::characteristic_vocabulary::{
    CharacteristicLexeme, lookup_object_selector_lexeme,
};

use super::super::{MachineResult, OracleTokenCursor};
use super::{LocalObjectReference, NumericAtom, NumericExpression, NumericObjectProperty};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourcePropertyState {
    SourceReference,
    PossessiveObject,
    Property,
    Complete,
}

/// Recognizes a numeric property of the current ability source. The object
/// noun is lexical evidence for the self-reference, not a new runtime object
/// domain, so all accepted surfaces lower through `LocalObjectReference`.
pub(in crate::oracle::canonical) fn recognize_source_object_property(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let mut state = SourcePropertyState::SourceReference;
    let mut property = None;
    loop {
        state = match state {
            SourcePropertyState::SourceReference => {
                cursor.enter("numeric.object-property.source-reference");
                let reference = cursor.consume_type("referenceWord")?;
                cursor.require(
                    reference.raw.eq_ignore_ascii_case("this"),
                    "the current source reference `this`",
                )?;
                SourcePropertyState::PossessiveObject
            }
            SourcePropertyState::PossessiveObject => {
                cursor.enter("numeric.object-property.possessive-object");
                let object = cursor.consume_type("possessiveTypeWord")?;
                cursor.require(
                    registered_possessive_object(&object.raw),
                    "a registered possessive card type or object domain",
                )?;
                SourcePropertyState::Property
            }
            SourcePropertyState::Property => {
                cursor.enter("numeric.object-property.property");
                if loyalty_property_at(cursor, 0) {
                    // `this planeswalker's loyalty`: the loyalty counters
                    // on the source (CR 306.5b).
                    cursor.consume("loyalty")?;
                    return source_loyalty(cursor);
                }
                let token = cursor.consume_type("propertyWord")?;
                property = Some(if token.raw.eq_ignore_ascii_case("power") {
                    NumericObjectProperty::Power
                } else if token.raw.eq_ignore_ascii_case("toughness") {
                    NumericObjectProperty::Toughness
                } else {
                    return Err(cursor.fail("`power` or `toughness`"));
                });
                SourcePropertyState::Complete
            }
            SourcePropertyState::Complete => {
                cursor.enter("numeric.object-property.complete");
                return Ok(NumericExpression::ObjectProperty {
                    object: LocalObjectReference::SourceSelf,
                    property: cursor
                        .require_value(property, "a populated numeric object property")?,
                });
            }
        };
    }
}

/// The end of the source's own printed name written in the possessive
/// (`Skanos's`, `Captain America's`) at the cursor: the lexical name resolver
/// links the name and leaves the possessive suffix outside the link's span.
/// A link to another card never names the source.
pub(in crate::oracle::canonical) fn possessive_source_name_end(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    let position = cursor.position();
    let link = cursor.source_names().iter().find(|link| {
        link.token_start == position
            && matches!(
                link.kind,
                crate::oracle::syntax::NameLinkKind::CurrentCard
                    | crate::oracle::syntax::NameLinkKind::CurrentFace
            )
    })?;
    let last = cursor
        .token_slice(link.token_end.checked_sub(1)?, link.token_end)
        .first()?;
    (link.token_end > position && link.span_end < last.span_end).then_some(link.token_end)
}

/// Lexical lookahead for `NAME's power|toughness` naming the ability source.
pub(in crate::oracle::canonical) fn source_name_possessive_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    possessive_source_name_end(cursor).is_some_and(|end| {
        cursor
            .token_slice(end, end + 1)
            .first()
            .is_some_and(|token| {
                object_property_word(&token.raw).is_some()
                    || token.raw.eq_ignore_ascii_case("loyalty")
            })
    })
}

/// `NAME's power|toughness|loyalty` (CR 201.5): the source named by its own printed
/// name, the same object `this creature's power` reads (live, or as last
/// known information once it left, CR 608.2h).
pub(in crate::oracle::canonical) fn recognize_source_name_possessive_property(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.source-name-possessive.name");
    let end = cursor.require_value(
        possessive_source_name_end(cursor),
        "the source's own name in the possessive",
    )?;
    cursor.advance_to(end)?;
    cursor.enter("numeric.source-name-possessive.property");
    if loyalty_property_at(cursor, 0) {
        // `Nissa's loyalty`: the loyalty counters on the source (CR 306.5b).
        cursor.consume("loyalty")?;
        return source_loyalty(cursor);
    }
    let property = cursor
        .peek()
        .and_then(object_property_word)
        .ok_or_else(|| cursor.fail("`power` or `toughness`"))?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    Ok(NumericExpression::ObjectProperty {
        object: LocalObjectReference::SourceSelf,
        property,
    })
}

/// Whether `loyalty` is the word at `offset`. A permanent's loyalty is the
/// number of loyalty counters on it (CR 306.5b): it is no characteristic
/// of its own, so every possessive read of it is a counter count of the
/// object the possessive names.
pub(in crate::oracle::canonical) fn loyalty_property_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("loyalty"))
}

fn loyalty_counter(
    cursor: &OracleTokenCursor<'_>,
) -> MachineResult<crate::oracle::counter_name::CounterName> {
    cursor.require_value(
        crate::oracle::counter_name::CounterName::from_parts(["loyalty"]),
        "the loyalty counter name",
    )
}

/// The source's loyalty: the loyalty counters on it (CR 306.5b), the same
/// count `the number of loyalty counters on this planeswalker` reads.
fn source_loyalty(cursor: &OracleTokenCursor<'_>) -> MachineResult<NumericExpression> {
    Ok(NumericExpression::CountCounters {
        object: LocalObjectReference::SourceSelf,
        counter: loyalty_counter(cursor)?,
    })
}

/// The loyalty of one object a possessive names (`its loyalty`, CR
/// 306.5b): the loyalty counters on it, read live while it is the same
/// permanent, else from its last known information (CR 608.2h). The source
/// reads its own counters; a set of objects has no single loyalty.
pub(in crate::oracle::canonical) fn object_loyalty(
    cursor: &OracleTokenCursor<'_>,
    reference: super::PermanentEffectReference,
) -> MachineResult<NumericExpression> {
    cursor.require(
        super::singular_reference(reference),
        "one object whose loyalty the possessive reads, not a set of objects",
    )?;
    if reference == super::PermanentEffectReference::Source(LocalObjectReference::SourceSelf) {
        return source_loyalty(cursor);
    }
    Ok(NumericExpression::Quantity(Box::new(
        super::NumericQuantity::Counters {
            counter: Some(loyalty_counter(cursor)?),
            holder: super::CounterHolder::Object(reference),
        },
    )))
}

/// The reference a read of the program's moved card target uses: a card a
/// card zone change of the program declared and moved is no permanent slot
/// of the reader, but the object that move produced (CR 400.7, 608.2c), the
/// same object `that card's` names. Any other reference is unchanged.
fn moved_card_target_read(
    environment: &super::BindingEnvironment,
    reference: super::PermanentEffectReference,
) -> super::PermanentEffectReference {
    match reference {
        super::PermanentEffectReference::Target(binding)
            if environment
                .card_target
                .as_ref()
                .is_some_and(|target| target.binding == binding) =>
        {
            super::PermanentEffectReference::ActionResult(super::ActionResultReference {
                effect_index: binding.effect_index,
                permanent: false,
            })
        }
        reference => reference,
    }
}

/// Lexical lookahead for `this NOUN's loyalty` naming the source (CR
/// 306.5b); the source-property reader proves the possessive noun.
pub(in crate::oracle::canonical) fn source_loyalty_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .token_slice(cursor.position() + 1, cursor.position() + 2)
            .first()
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
        && loyalty_property_at(cursor, 2)
}

/// `its PROPERTY` naming a card target a card zone change of the program
/// declared and moved (`Return target creature card from your graveyard to
/// your hand. You gain life equal to its mana value`): the card that move
/// produced, read as `that card's` reads it (CR 400.7, 608.2c). The parent
/// proves that `binding` is the program's moved card target. A card that
/// left the battlefield keeps no counters (CR 122.2), so loyalty is no
/// property of it here.
pub(in crate::oracle::canonical) fn recognize_moved_card_possessive_property(
    cursor: &mut OracleTokenCursor<'_>,
    binding: super::TargetBinding,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.possessive.moved-card");
    cursor.consume("its")?;
    let property = super::recognize_selector_numeric_property(cursor)?;
    super::bound_object_numeric_property(
        super::PermanentEffectReference::ActionResult(super::ActionResultReference {
            effect_index: binding.effect_index,
            permanent: false,
        }),
        property,
        super::ObjectPredicate::ObjectKind(super::ObjectKind::Card),
    )
    .map_err(|expected| cursor.fail(expected))
}

fn object_property_word(raw: &str) -> Option<NumericObjectProperty> {
    if raw.eq_ignore_ascii_case("power") {
        Some(NumericObjectProperty::Power)
    } else if raw.eq_ignore_ascii_case("toughness") {
        Some(NumericObjectProperty::Toughness)
    } else {
        None
    }
}

/// The index space of the object a static modifier is being applied to
/// (`Each creature you control gets +1/+1 for each +1/+1 counter on it`,
/// `Equipped creature gets +X/+X, where X is its mana value`, CR 611.3a): one
/// reserved action-result key, disjoint from every action index, from the
/// outcome producer space (`PRIOR_STEP_RESULT_OFFSET`), from the moved and
/// event sets and from loop variables (`ITERATION_MEMBER_OFFSET`). The
/// lowering reads it as `{"kind":"affectedObject"}`, which the engine
/// evaluates once per affected object; it is never an action's result.
pub(in crate::oracle::canonical) const AFFECTED_OBJECT_MEMBER: usize = (1 << 21) + 2;

/// The singular reference a static modifier's amount reads for the object it
/// applies to: the clause subject its pronoun names when the modified object
/// is not the source itself (an attached permanent, each member of a
/// distributed collection).
pub(in crate::oracle::canonical) fn affected_object_member_reference()
-> super::PermanentEffectReference {
    super::PermanentEffectReference::ActionResult(super::ActionResultReference {
        effect_index: AFFECTED_OBJECT_MEMBER,
        permanent: true,
    })
}

/// The gendered possessives Oracle uses for a named legendary source (`Storm
/// deals damage equal to her power`). They name only the ability's own source.
fn gendered_possessive(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("her") || raw.eq_ignore_ascii_case("his")
}

/// Lexical lookahead for `its|her|his power|toughness`; the parent decides
/// whether a subject antecedent exists before the child is allowed to read it.
pub(in crate::oracle::canonical) fn subject_possessive_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("its") || gendered_possessive(raw))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| object_property_word(raw).is_some())
}

/// `its power|toughness` bound to the subject supplied by the enclosing action
/// frame. The pronoun never mints a reference: without a parent subject the
/// arithmetic grammar does not offer this child at all. A gendered `her|his`
/// names a character (CR 201.5): it is accepted only when the subject is the
/// ability's own source.
pub(in crate::oracle::canonical) fn recognize_subject_possessive_property(
    cursor: &mut OracleTokenCursor<'_>,
    subject: LocalObjectReference,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.subject-possessive.pronoun");
    let pronoun = cursor.peek().unwrap_or_default().to_owned();
    if gendered_possessive(&pronoun) {
        cursor.require(
            subject == LocalObjectReference::SourceSelf,
            "a gendered possessive whose antecedent is the named source",
        )?;
        cursor.consume(&pronoun)?;
    } else {
        cursor.consume("its")?;
    }
    cursor.enter("numeric.subject-possessive.property");
    let property = cursor
        .peek()
        .and_then(object_property_word)
        .ok_or_else(|| cursor.fail("`power` or `toughness`"))?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    Ok(NumericExpression::ObjectProperty {
        object: subject,
        property,
    })
}

/// `its power|toughness|mana value` outside an action frame that supplies a
/// subject (`create X tokens, where X is its power`): the possessive names
/// the object the binding environment binds to a bare `it`. A lexical
/// antecedent of the program wins; otherwise the event's grammatical
/// subject (`When enchanted creature dies`), whose last known information
/// answers the read after it left (CR 608.2h). Without either the reader
/// fails; the pronoun never mints a reference.
pub(in crate::oracle::canonical) fn environment_possessive_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("its")
            || (raw.eq_ignore_ascii_case("their") && distributive_member_subject(cursor))
    }) && (super::numeric_property_starts_at(cursor, 1) || loyalty_property_at(cursor, 1))
}

/// Lexical lookahead for `their PROPERTY` naming the iterated member of a
/// distributive plural subject: it wins over any other antecedent the
/// parent supplies, as `its` of a singular clause subject does.
pub(in crate::oracle::canonical) fn distributive_member_possessive_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("their"))
        && environment_possessive_property_starts(cursor)
}

/// Whether the clause subject is one iterated member of a distributive
/// plural subject, which a plural `their` names (CR 608.2c).
fn distributive_member_subject(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.binding_environment().is_some_and(|environment| {
        environment.distributive_subject && environment.subject.is_some()
    })
}

pub(in crate::oracle::canonical) fn recognize_environment_possessive_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.possessive.pronoun");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("their"))
    {
        cursor.require(
            environment.distributive_subject && environment.subject.is_some(),
            "a distributive member subject that `their` names",
        )?;
        cursor.consume("their")?;
    } else {
        cursor.consume("its")?;
    }
    cursor.enter("numeric.possessive.property");
    if loyalty_property_at(cursor, 0) {
        cursor.consume("loyalty")?;
        cursor.enter("numeric.possessive.loyalty-antecedent");
        // The same singular antecedent every possessive read names; the
        // property-specific fallbacks below (a cast record, a paid cost)
        // record no counters.
        let reference = match super::prior_step_possessive_antecedent(environment) {
            Some(reference) => reference,
            None => super::resolve_possessive_antecedent(environment)
                .map_err(|expected| cursor.fail(expected))?,
        };
        return object_loyalty(cursor, moved_card_target_read(environment, reference));
    }
    let property = super::recognize_selector_numeric_property(cursor)?;
    cursor.enter("numeric.possessive.antecedent");
    // The one possessive resolver: the clause subject, else the program's
    // singular antecedent, else the object the producing instruction of an
    // outcome selected or moved (`If you do, you lose life equal to its
    // mana value`), else the event's grammatical subject.
    let reference = match super::prior_step_possessive_antecedent(environment) {
        Some(reference) => reference,
        None => match super::resolve_possessive_antecedent(environment) {
            Ok(reference) => reference,
            // `Draw cards equal to the sacrificed creature's toughness, then
            // discard cards equal to its power`: the one object a cost of
            // this activation paid with, the farthest producer.
            Err(expected) => {
                // `Whenever you cast a spell, ... equal to its mana value`:
                // with no lexical antecedent at all, the spell the event's
                // record keeps (CR 601.2i, 603.2, 707.10), as `that spell's`
                // reads it. A subject, an object or a result keeps its own
                // diagnostic.
                if let Some(value) = event_spell_possessive_property(environment, property) {
                    return Ok(value);
                }
                // A spell's additional cost is not installed in the frame:
                // the same sentence's one `the sacrificed NOUN's` read names
                // that object for the possessive.
                return super::cost_paid_antecedent(environment, &[], expected)
                    .map(|slot| slot.property(property))
                    .or_else(|| {
                        // Only when nothing else is installed: a subject or
                        // an object set keeps its own diagnostic.
                        (environment.subject.is_none()
                            && environment.object.is_none()
                            && environment.result_object.is_none())
                        .then(|| super::sentence_cost_paid_possessive(cursor, property))
                        .flatten()
                    })
                    .ok_or_else(|| cursor.fail(expected));
            }
        },
    };
    // The card target a card zone change of the program moved is read as
    // the card that move produced (`Return target creature card ... You
    // gain life equal to its mana value`), as `that card's` reads it.
    let reference = moved_card_target_read(environment, reference);
    // A declared target keeps the declared-slot property, validated against
    // its selector on lowering; a toughness read requires the creature
    // nominal its power and toughness are a creature's (CR 208.3).
    if let super::PermanentEffectReference::Target(binding) = reference {
        return Ok(match property {
            super::SelectorNumericProperty::Power => NumericExpression::PowerOf(binding),
            super::SelectorNumericProperty::ManaValue => NumericExpression::ManaValueOf(binding),
            super::SelectorNumericProperty::Toughness => {
                NumericExpression::QualifiedTargetProperty {
                    object: binding,
                    required_nominal: super::ObjectPredicate::CardType(
                        super::ObjectCardType::Creature,
                    ),
                    property,
                }
            }
        });
    }
    super::bound_object_numeric_property(
        reference,
        property,
        super::ObjectPredicate::ObjectKind(super::ObjectKind::Permanent),
    )
    .map_err(|expected| cursor.fail(expected))
}

/// The possessive property of the spell a cast (or cast-or-copy) record
/// keeps, when the environment installs no lexical antecedent the
/// possessive could name instead: its mana value (both records), or its
/// power (a cast record only, CR 208.1). Toughness is not recorded.
fn event_spell_possessive_property(
    environment: &super::BindingEnvironment,
    property: super::SelectorNumericProperty,
) -> Option<NumericExpression> {
    if environment.subject.is_some()
        || environment.object.is_some()
        || environment.result_object.is_some()
        || environment.declared_target.is_some()
        || environment.frame.prior_step_result.is_some()
    {
        return None;
    }
    match property {
        super::SelectorNumericProperty::ManaValue
            if environment.frame.spell_mana_value_recorded() =>
        {
            Some(NumericExpression::EventValue(
                super::EventNumericBinding::CastSpellManaValue,
            ))
        }
        super::SelectorNumericProperty::Power if environment.frame.event_spell => Some(
            NumericExpression::Quantity(Box::new(super::NumericQuantity::EventSpellPower)),
        ),
        _ => None,
    }
}

/// Lexical lookahead for `the sacrificed NOUN's ...` and the other
/// cost-paid object properties (`cost_paid_object.rs`).
pub(in crate::oracle::canonical) fn sacrificed_cost_object_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    super::cost_paid_object_property_starts(cursor)
}

/// `the sacrificed NOUN's power|toughness`: a characteristic of the permanent
/// sacrificed to pay a cost of this ability (CR 601.2h, 602.2b), read as last
/// known information when the cost was paid (CR 608.2h). The symbolic
/// reference is resolved against a same-face cost producer after card
/// composition; it never borrows another object.
pub(in crate::oracle::canonical) fn recognize_sacrificed_cost_object_property(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    super::recognize_cost_paid_object_property(cursor)
}

/// The registered nominal of one plain (non-possessive) noun token at
/// `offset`: a card type or an object domain (`card`, `creature`, `spell`).
fn plain_nominal_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<super::TargetNominal> {
    let token = cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")?;
    match lookup_object_selector_lexeme(&token.raw) {
        Some(CharacteristicLexeme::CardType(value)) => Some(super::TargetNominal::CardType(value)),
        Some(CharacteristicLexeme::ObjectDomain(value)) => {
            Some(super::TargetNominal::Domain(value))
        }
        _ => None,
    }
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The width of `power`, `toughness` or `mana value` at `offset`.
fn property_width_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word_at(cursor, offset, "mana") && word_at(cursor, offset + 1, "value") {
        Some(2)
    } else if word_at(cursor, offset, "power") || word_at(cursor, offset, "toughness") {
        Some(1)
    } else {
        None
    }
}

/// Lexical lookahead for the postposed genitive `the PROPERTY of that
/// NOUN` and `the PROPERTY of the VERBed NOUN`. A sacrificed or tapped
/// object keeps its cost-paid reader (`cost_paid_object.rs`).
pub(in crate::oracle::canonical) fn of_genitive_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let Some(width) = word_at(cursor, 0, "the")
        .then(|| property_width_at(cursor, 1))
        .flatten()
    else {
        return false;
    };
    let at = 1 + width;
    if !word_at(cursor, at, "of") {
        return false;
    }
    if word_at(cursor, at + 1, "that") {
        return plain_nominal_at(cursor, at + 2).is_some();
    }
    // `the exiled card`, `the creature exiled this way`, `the creature that
    // died`: the shared definite description reader.
    super::postposed_description_starts_at(cursor, at + 1)
}

/// `the PROPERTY of that NOUN`, `the PROPERTY of the VERBed NOUN`: the
/// postposed genitive of the same singular object `that NOUN's PROPERTY`
/// and `the VERBed NOUN's PROPERTY` read (CR 208, 202.3), resolved by the
/// binding environment's nominal and result readers. The object is read
/// live while it is the same object, else as last known information (CR
/// 400.7, 608.2h). A nominal without an antecedent fails; it never mints a
/// reference.
pub(in crate::oracle::canonical) fn recognize_of_genitive_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.of-genitive.property");
    cursor.consume("the")?;
    let property = super::recognize_selector_numeric_property(cursor)?;
    cursor.consume("of")?;
    cursor.enter("numeric.of-genitive.reference");
    if word_at(cursor, 0, "that") {
        cursor.consume("that")?;
        let nominal = plain_nominal_at(cursor, 0)
            .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
        cursor.enter("numeric.of-genitive.antecedent");
        return nominal_antecedent_property(cursor, environment, nominal, property, false);
    }
    // `the PROPERTY of the VERBed NOUN`, `... of the NOUN VERBed this
    // way`, `... of the NOUN that died`: the one definite description
    // reader resolves the producer (an earlier action, a cost of this
    // ability, the event's departed object) or fails explicitly.
    cursor.enter("numeric.of-genitive.description");
    super::recognize_described_object_property(cursor, environment, property)
}

/// The property of the one antecedent a definite nominal names (`that
/// spell`, `the creature`), read through the binding environment's shared
/// antecedent registry (CR 608.2c): a declared target keeps its slot; in a
/// cast trigger `spell` without a declared spell target is the spell the
/// cast record binds (CR 601.2c, 603.2); any other antecedent is read live
/// while it is the same object, else as last known information (CR 400.7,
/// 608.2h). With `cost_fallback` an unresolved nominal may still name the
/// object a cost of this ability paid with, the farthest producer (CR
/// 602.2b). Without any antecedent the read fails; it never mints one.
fn nominal_antecedent_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
    nominal: super::TargetNominal,
    property: super::SelectorNumericProperty,
    cost_fallback: bool,
) -> MachineResult<NumericExpression> {
    let resolved = super::resolve_condition_antecedent(environment, &[nominal]);
    let event_spell = environment.frame.spell_mana_value_recorded()
        && nominal == super::TargetNominal::Domain(super::ObjectKind::Spell)
        && property == super::SelectorNumericProperty::ManaValue;
    let reference = match resolved {
        Ok(reference @ super::PermanentEffectReference::Target(_)) => reference,
        _ if event_spell => {
            return Ok(NumericExpression::EventValue(
                super::EventNumericBinding::CastSpellManaValue,
            ));
        }
        Ok(reference) => reference,
        Err(expected) if cost_fallback => {
            return super::cost_paid_antecedent(environment, &[nominal], expected)
                .map(|slot| slot.property(property))
                .ok_or_else(|| {
                    cursor.fail("a preceding target or an event object with this nominal")
                });
        }
        Err(_) => {
            return Err(cursor.fail("a preceding target or an event object with this nominal"));
        }
    };
    // An event's observed object is read only where the runtime records it.
    if let super::PermanentEffectReference::Observed(observed) = reference {
        cursor.require(
            matches!(
                observed,
                super::TypedObservedEventObject::EventPermanent
                    | super::TypedObservedEventObject::EnteringPermanent
                    | super::TypedObservedEventObject::MovedOntoBattlefield
                    | super::TypedObservedEventObject::CombatCounterpart
            ),
            "a preceding target or an event object with this nominal",
        )?;
    }
    super::bound_object_numeric_property(reference, property, nominal.as_predicate())
        .map_err(|expected| cursor.fail(expected))
}

/// Lexical lookahead for the definite genitive `the NOUN's PROPERTY` (`the
/// spell's mana value`, `the creature's power`): `the`, a registered nominal
/// in the possessive and `power`, `toughness` or `mana value`. A participle
/// description (`the sacrificed creature's power`) is not this form: the
/// possessive must follow `the` directly.
pub(in crate::oracle::canonical) fn definite_genitive_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "the")
        && cursor
            .token_slice(cursor.position() + 1, cursor.position() + 2)
            .first()
            .is_some_and(|token| {
                token.token_type == "possessiveTypeWord"
                    && super::possessive_nominal(&token.raw).is_some()
            })
        && property_width_at(cursor, 2).is_some()
}

/// `the NOUN's PROPERTY` as a numeric primary (CR 608.2c): the definite
/// description names the one antecedent of its nominal, exactly as `that
/// NOUN's PROPERTY` does, through the shared antecedent registry
/// (`nominal_antecedent_property`). `Destroy target artifact. ... equal to
/// the artifact's mana value` reads the declared slot; `Whenever a player
/// casts a noncreature spell, ... where X is the spell's mana value` reads
/// the cast record. Without an antecedent of that nominal the description
/// is a committed diagnostic.
pub(in crate::oracle::canonical) fn recognize_definite_genitive_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.definite-genitive.reference");
    cursor.consume("the")?;
    cursor.enter("numeric.definite-genitive.nominal");
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = super::possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    cursor.enter("numeric.definite-genitive.property");
    let property = super::recognize_selector_numeric_property(cursor)?;
    cursor.enter("numeric.definite-genitive.antecedent");
    nominal_antecedent_property(cursor, environment, nominal, property, true)
}

/// A possessive registered card type or object domain (`creature's`,
/// `permanent's`): the object word of `this NOUN's PROPERTY`.
pub(in crate::oracle::canonical) fn registered_possessive_object(raw: &str) -> bool {
    let Some(base) = raw.strip_suffix("'s").or_else(|| raw.strip_suffix("’s")) else {
        return false;
    };
    matches!(
        lookup_object_selector_lexeme(base),
        Some(CharacteristicLexeme::CardType(_) | CharacteristicLexeme::ObjectDomain(_))
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VariableDefinitionState {
    Where,
    Variable,
    Copula,
    Value,
    Complete,
}

/// Recognizes a source-property variable definition such as
/// `where X is this creature's power`. The parent supplies the variable it
/// expects to bind, so this child cannot silently bind a different symbol.
pub(in crate::oracle::canonical) fn recognize_source_property_variable_definition(
    cursor: &mut OracleTokenCursor<'_>,
    expected_variable: NumericAtom,
) -> MachineResult<NumericExpression> {
    let mut state = VariableDefinitionState::Where;
    let mut expression = None;
    loop {
        state = match state {
            VariableDefinitionState::Where => {
                cursor.enter("numeric.variable-definition.where");
                cursor.consume("where")?;
                VariableDefinitionState::Variable
            }
            VariableDefinitionState::Variable => {
                cursor.enter("numeric.variable-definition.variable");
                cursor.require(
                    expected_variable == NumericAtom::VariableX,
                    "the X variable binding requested by the parent",
                )?;
                let variable = cursor.consume_type("quantity")?;
                cursor.require(variable.raw.eq_ignore_ascii_case("x"), "the variable X")?;
                VariableDefinitionState::Copula
            }
            VariableDefinitionState::Copula => {
                cursor.enter("numeric.variable-definition.copula");
                cursor.consume("is")?;
                VariableDefinitionState::Value
            }
            VariableDefinitionState::Value => {
                cursor.enter("numeric.variable-definition.value");
                expression = Some(recognize_source_object_property(cursor)?);
                VariableDefinitionState::Complete
            }
            VariableDefinitionState::Complete => {
                cursor.enter("numeric.variable-definition.complete");
                return cursor.require_value(expression, "a source-property value for X");
            }
        };
    }
}

#[cfg(test)]
#[path = "numeric_object_property_tests.rs"]
mod tests;

pub(in crate::oracle::canonical) fn source_counter_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["the", "number", "of"].iter().enumerate().all(|(i, word)| {
        cursor
            .peek_ahead(i)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    }) && cursor.peek_ahead(3).is_some()
        && cursor
            .token_slice(cursor.position() + 3, cursor.position() + 4)
            .first()
            .is_some_and(|token| {
                matches!(
                    token.token_type.as_str(),
                    "counterNamePart" | "counterValue"
                )
            })
        // `the number of +1/+1 counters removed this way` restates the
        // number this activation's cost chose: the shared counted
        // collection reads it, never a holder of counters.
        && {
            let mut counted = cursor.clone();
            counted.advance_to(counted.position() + 3).is_err()
                || !super::cost_chosen_amount_reference_starts(&counted)
        }
}

/// Pure source query. Counter names remain data from the shared bounded slot.
/// The caller supplies source availability; no event/pronoun binding is minted.
pub(in crate::oracle::canonical) fn recognize_source_counter_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.source-counter.quantity");
    cursor.consume_phrase(&["the", "number", "of"])?;
    recognize_source_counter_operand(cursor)
}

/// `COUNTER-NAME counter(s) HOLDER`: the counted operand shared by the
/// `the number of` quantity and the `for each` multiplier. The holder is one
/// object or player:
///
/// ```text
/// Holder := "on" "this" PermanentNoun        the source (`this Equipment`)
///         | "on" SourceName                  the source by its name (CR 201.5)
///         | "on" ("it" | "him" | "her")      the source, as the binding
///                                            environment's antecedent
///         | "you" "have"                     the controller's counters (CR 122.1)
///         | "your" "opponents" "have"        the opponents' total
///         | BoundPlayer ("has" | "have")     `they`, `that player`, `its
///                                            controller` (binding environment)
///         | ("on" | "among") Collection      each permanent of a battlefield
///                                            collection (`lands you control`)
/// ```
///
/// Any other holder fails explicitly; a pronoun never mints a reference.
pub(in crate::oracle::canonical) fn recognize_source_counter_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let counter = super::recognize_counter_name(cursor)?;
    let noun = cursor
        .peek()
        .ok_or_else(|| cursor.fail("counter or counters"))?
        .to_owned();
    cursor.consume(&noun)?;
    cursor.enter("numeric.source-counter.source");
    if word_at(cursor, 0, "you") && word_at(cursor, 1, "have") {
        cursor.enter("numeric.player-counter.holder");
        cursor.consume_phrase(&["you", "have"])?;
        return Ok(NumericExpression::PlayerFact {
            player: super::LocalPlayerReference::Controller,
            fact: super::PlayerNumericFact::Counters(counter),
        });
    }
    // `poison counters your opponents have` (CR 122.1): the total over the
    // controller's opponents.
    if word_at(cursor, 0, "your") && word_at(cursor, 1, "opponents") && word_at(cursor, 2, "have") {
        cursor.enter("numeric.player-counter.opponents");
        cursor.consume_phrase(&["your", "opponents", "have"])?;
        return Ok(NumericExpression::Quantity(Box::new(
            super::NumericQuantity::OpponentCounters(counter),
        )));
    }
    // `poison counters they have`, `... that player has`, `... its
    // controller has`: the counters of the player the binding environment
    // resolves; without an antecedent the resolver fails.
    if super::numeric_bound_player_starts(cursor) && !word_at(cursor, 0, "on") {
        cursor.enter("numeric.player-counter.bound");
        let player = super::recognize_numeric_bound_player(cursor)?;
        cursor.enter("numeric.player-counter.verb");
        let verb = if word_at(cursor, 0, "has") {
            "has"
        } else {
            "have"
        };
        cursor.consume(verb)?;
        return Ok(NumericExpression::PlayerFact {
            player: super::LocalPlayerReference::Bound(player),
            fact: super::PlayerNumericFact::Counters(counter),
        });
    }
    // `lore counters among Sagas you control` (CR 122.1): the counters of
    // one kind on each permanent of a battlefield collection, the same
    // holder as `on lands you control`.
    if word_at(cursor, 0, "among") {
        cursor.enter("numeric.source-counter.among");
        cursor.consume("among")?;
        let holder = super::recognize_counter_query_holder_collection(cursor)?;
        return Ok(NumericExpression::Quantity(Box::new(
            super::NumericQuantity::Counters {
                counter: Some(counter),
                holder,
            },
        )));
    }
    cursor.consume("on")?;
    if word_at(cursor, 0, "this") {
        cursor.consume("this")?;
        let noun = cursor
            .peek()
            .ok_or_else(|| cursor.fail("a registered source object noun"))?
            .to_owned();
        cursor.require(
            source_noun_on_battlefield(&noun),
            "a source noun compatible with the proved battlefield information context",
        )?;
        cursor.consume(&noun)?;
    } else if ["it", "him", "her"]
        .iter()
        .any(|pronoun| word_at(cursor, 0, pronoun))
    {
        // `+1/+1 counters on it`: the one antecedent the binding
        // environment resolves. The source keeps its established read;
        // another singular object (a target, the triggering permanent, the
        // object an earlier action affected) reads its own counters, or its
        // last known counters once it left (CR 608.2h). A player or a set
        // fails in the resolver.
        cursor.enter("numeric.source-counter.pronoun");
        let antecedent = super::recognize_counter_holder_pronoun(cursor)?;
        if antecedent != super::PermanentEffectReference::Source(LocalObjectReference::SourceSelf) {
            return Ok(NumericExpression::Quantity(Box::new(
                super::NumericQuantity::Counters {
                    counter: Some(counter),
                    holder: super::CounterHolder::Object(antecedent),
                },
            )));
        }
    } else {
        cursor.enter("numeric.source-counter.name");
        let names = cursor.source_names().to_vec();
        if names.is_empty()
            || !super::source_reference_starts_at(cursor.position(), None, &names, None)
        {
            // `+1/+1 counters on lands you control`: the counters of one
            // kind on each permanent of a battlefield collection.
            cursor.enter("numeric.source-counter.collection");
            let holder = super::recognize_counter_query_holder_collection(cursor)?;
            return Ok(NumericExpression::Quantity(Box::new(
                super::NumericQuantity::Counters {
                    counter: Some(counter),
                    holder,
                },
            )));
        }
        let reference = super::recognize_source_reference(cursor, &names, None)?;
        cursor.require(
            reference == LocalObjectReference::SourceSelf,
            "the ability's own source",
        )?;
    }
    Ok(NumericExpression::CountCounters {
        object: LocalObjectReference::SourceSelf,
        counter,
    })
}

/// A noun naming the source as a permanent: a permanent card type, the
/// permanent or card domain, or a subtype (`this Equipment`, `this Saga`).
fn source_noun_on_battlefield(noun: &str) -> bool {
    match lookup_object_selector_lexeme(noun) {
        Some(CharacteristicLexeme::CardType(kind)) => kind.may_appear_on_permanent(),
        Some(CharacteristicLexeme::ObjectDomain(
            crate::oracle::characteristic_vocabulary::ObjectDomain::Permanent
            | crate::oracle::characteristic_vocabulary::ObjectDomain::Card,
        )) => true,
        Some(_) => false,
        None => crate::oracle::characteristic_vocabulary::lookup_noncreature_subtype(noun)
            .is_some_and(|subtype| subtype == noun),
    }
}

/// The genitive `that NOUN's PROPERTY` read through the one antecedent
/// registry. A cast record publishes its spell's power (CR 208.1, 601.2i):
/// `Whenever you cast a creature spell, ... equal to that spell's power`
/// reads the recorded spell unless a lexical spell target of the program has
/// that nominal. Every other genitive is resolved by the shared registry
/// reader, which reports an absent antecedent as a committed diagnostic.
pub(in crate::oracle::canonical) fn recognize_registry_genitive_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> MachineResult<NumericExpression> {
    if event_spell_power_starts(cursor, environment) {
        cursor.enter("numeric.genitive.event-spell-power");
        cursor.consume("that")?;
        cursor.consume_type("possessiveTypeWord")?;
        cursor.consume("power")?;
        return Ok(NumericExpression::Quantity(Box::new(
            super::NumericQuantity::EventSpellPower,
        )));
    }
    super::recognize_bound_object_property(cursor, environment)
}

fn event_spell_power_starts(
    cursor: &OracleTokenCursor<'_>,
    environment: &super::BindingEnvironment,
) -> bool {
    let spell = super::TargetNominal::Domain(super::ObjectKind::Spell);
    environment.frame.event_spell
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .token_slice(cursor.position() + 1, cursor.position() + 2)
            .first()
            .is_some_and(|token| {
                token.token_type == "possessiveTypeWord"
                    && super::possessive_nominal(&token.raw) == Some(spell)
            })
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("power"))
        && !matches!(
            super::resolve_condition_antecedent(environment, &[spell]),
            Ok(super::PermanentEffectReference::Target(_))
        )
}
