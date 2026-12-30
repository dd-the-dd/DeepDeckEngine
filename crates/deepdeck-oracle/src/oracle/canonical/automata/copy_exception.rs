//! The copiable-value exceptions of a copy (CR 707.9b, 707.10).
//!
//! ```text
//! Exceptions := "," "except" ["that"] Item ( "and" Item
//!                                          | ("," Item)+ "," "and" Item )
//! Item       := [Subject] ("is"|"are") Complement | Subject's Complement
//!             | ("its" | "his" | "her") "name" "is" LinkedName
//!             | [Subject] ("has"|"have") GrantedList
//!             | [Subject] ("has"|"have") "no" "mana" "cost"
//!             | [Subject] ("isn't"|"aren't") "legendary"
//!             | [Subject] ("enters"|"enter") "with" EntryCounters
//!               ["if" "it's" Article CARD-TYPE]
//! Subject    := "it" | "he" | "she" | "they"
//!             | "the" ("copy"|"copies"|"token"|"tokens")
//!             | "those" PLURAL-CARD-TYPE
//! Complement := "not" "legendary" | [Article] [Supertypes] [PT] [Colors]
//!               [TypeNouns] ["in" "addition" "to" ("its"|"their") "other"
//!               (["creature"] "types" | "colors" ["and" "types"])]
//!
//! A legendary character's copy is named by its gendered pronouns (`except
//! his name is Hulkling, Young Avenger, he's 4/4`, CR 201.5): `he`/`she`
//! name the same copy as `it`. `its name is NAME` takes the name the lexical
//! resolver linked at that position; an unlinked name fails.
//! ```
//!
//! A serial list (`except it's white, it has no mana cost, and it's a
//! Zombie in addition to its other types`, CR 702.128a) is one list: its
//! comma-separated items are accepted only when an `and` closes the list,
//! otherwise the comma belongs to the enclosing sentence and the list ends
//! before it. `its other creature types` retains the copied creature types
//! and is admitted only when every added type noun is a creature subtype.
//!
//! Every copy reads its exceptions here: a token copy, a permanent entering
//! as a copy and a copy of a spell or ability on the stack. The
//! characteristics are the shared characteristic-change frame's children;
//! the result is the typed modification list each copy lowers.
use super::super::OracleTokenCursor;
use super::*;

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The copiable-value exceptions of a copy (CR 707.9b). The characteristics
/// are the ones of the shared characteristic-change frame; `isn't
/// legendary` removes a supertype, which no `becomes` complement states.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TokenCopyExceptionsNode {
    pub changes: Option<BecomeTypesNode<()>>,
    pub not_legendary: bool,
    /// `except it has this ability` (CR 707.9b): the copy keeps the ability
    /// whose effect makes it a copy. Only a copy an ability creates of its
    /// own object can name `this ability`; other parents reject it.
    pub retains_this_ability: bool,
    /// `except it has no mana cost` (CR 702.128a, 702.129a): the copy's mana
    /// cost is a copiable value set to none (CR 202.1b, 707.9b); its mana
    /// value is then 0 (CR 202.3a).
    pub no_mana_cost: bool,
    /// `it enters with an additional +1/+1 counter on it [if it's a
    /// creature]` (CR 614.1c, 614.12): counters the copy enters with. No
    /// copiable value: only a copy that enters the battlefield has them.
    pub entry_counters: Vec<CopyEntryCountersNode>,
}

/// The counters one exception of an entering copy states, and the card type
/// the copy must have as it enters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CopyEntryCountersNode {
    pub counters: Vec<EntryCounterNode>,
    pub card_type: Option<ObjectCardType>,
}

/// The start of one exception item: a subject (with or without its
/// contracted copula), or a verb sharing the previous item's subject.
fn exception_item_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    copy_subject_width(cursor, offset).is_some()
        || name_exception_at(cursor, offset)
        || [
            "it's", "he's", "she's", "they're", "has", "have", "isn't", "aren't", "is", "are",
            "enters", "enter",
        ]
        .iter()
        .any(|word| word_at(cursor, offset, word))
}

/// `its|his|her name is`: the name exception's own subject and copula.
fn name_exception_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    ["its", "his", "her"]
        .iter()
        .any(|word| word_at(cursor, offset, word))
        && word_at(cursor, offset + 1, "name")
        && word_at(cursor, offset + 2, "is")
}

/// `its name is NAME` (CR 707.9b): the copy has the name the resolver
/// linked here, read whole even when it contains a comma. A name the
/// resolver did not link whole (`Mishra's Warform`, a character's new name)
/// is a given name (CR 201.2): the shared given-name reader's capitalized
/// words, with an epithet after a comma (`Ezri Dax, Newly Joined`).
fn recognize_name_exception<Subject>(
    cursor: &mut OracleTokenCursor<'_>,
    changes: &mut BecomeTypesNode<Subject>,
) -> super::super::MachineResult<()> {
    cursor.enter("token.copy.except.name");
    let possessive = cursor.peek().expect("a possessive pronoun").to_string();
    cursor.consume(&possessive)?;
    cursor.consume_phrase(&["name", "is"])?;
    cursor.enter("token.copy.except.name.link");
    cursor.require(changes.copy_name.is_none(), "one name exception")?;
    let position = cursor.position();
    let link = cursor
        .source_names()
        .iter()
        .find(|link| link.token_start == position && link.token_end > position)
        .map(|link| (link.token_end, link.canonical_name.clone()));
    let capitalized_at = |cursor: &OracleTokenCursor<'_>, index: usize| {
        cursor
            .token_slice(index, index + 1)
            .first()
            .is_some_and(|token| token.raw.chars().next().is_some_and(char::is_uppercase))
    };
    if let Some((end, name)) = link.filter(|(end, _)| !capitalized_at(cursor, *end)) {
        cursor.advance_to(end)?;
        changes.copy_name = Some(name);
        return Ok(());
    }
    cursor.enter("token.copy.except.name.given");
    let mut name = recognize_given_token_name(cursor)?;
    while cursor.peek() == Some(",") && capitalized_at(cursor, cursor.position() + 1) {
        cursor.consume(",")?;
        let epithet = recognize_given_token_name(cursor)?;
        name = format!("{name}, {epithet}");
    }
    changes.copy_name = Some(name);
    Ok(())
}

/// The subject of an exception item: the object being made (`it`, `they`)
/// or its definite description (`the copy`, `the copies`, `the token`,
/// `the tokens`, `those creatures`, CR 707.9b). Returns its token width.
fn copy_subject_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if ["it", "he", "she", "they"]
        .iter()
        .any(|word| word_at(cursor, offset, word))
    {
        return Some(1);
    }
    let definite = word_at(cursor, offset, "the")
        && ["copy", "copies", "token", "tokens"]
            .iter()
            .any(|noun| word_at(cursor, offset + 1, noun));
    // `those creatures`: the plural objects that become copies.
    let demonstrative = word_at(cursor, offset, "those")
        && cursor.peek_ahead(offset + 1).is_some_and(|raw| {
            use crate::oracle::characteristic_vocabulary::{AcceptedForms, lookup_card_type};
            lookup_card_type(raw, AcceptedForms::SingularOrPlural).is_some()
                && lookup_card_type(raw, AcceptedForms::SingularOnly).is_none()
        });
    (definite || demonstrative).then_some(2)
}

/// `, except it's 1/1 and it's a Nightmare in addition to its other types`,
/// `, except it has haste`, `, except they aren't legendary`, `, except that
/// the copy is red`. Each item is one copiable-value exception (CR 707.9b);
/// items are coordinated by `and`. The one reader of every copy: token
/// copies, entering copies (`entry_frame.rs`) and stack copies
/// (`stack_copy.rs`). An item it cannot read is an explicit failure.
pub(in crate::oracle::canonical) fn recognize_copy_exceptions(
    cursor: &mut OracleTokenCursor<'_>,
    plural: bool,
) -> super::super::MachineResult<TokenCopyExceptionsNode> {
    cursor.enter("token.copy.except");
    cursor.consume_phrase(&[",", "except"])?;
    // `except that the copy is red`: the complementizer before a subject.
    if word_at(cursor, 0, "that") && copy_subject_width(cursor, 1).is_some() {
        cursor.consume("that")?;
    }
    let mut exceptions = TokenCopyExceptionsNode::default();
    let mut changes = BecomeTypesNode::empty(());
    let number = if plural {
        TypeChangeNumber::Plural
    } else {
        TypeChangeNumber::Singular
    };
    let mut first = true;
    // The state before the first item introduced by a bare comma: restored
    // when no `and` closes the serial list, so the comma stays the
    // enclosing sentence's separator.
    let mut serial: Option<(
        OracleTokenCursor<'_>,
        BecomeTypesNode<()>,
        TokenCopyExceptionsNode,
    )> = None;
    let mut closed_by_and = false;
    loop {
        let tentative = serial.is_some() && !closed_by_and;
        match read_exception_item(cursor, first, number, &mut changes, &mut exceptions) {
            Ok(()) => {}
            // An unreadable item after a bare comma ends the tentative
            // serial list; the state before it is restored below.
            Err(_) if tentative => break,
            Err(failure) => return Err(failure),
        }
        first = false;
        cursor.enter("token.copy.except.separator");
        let mut next = cursor.clone();
        let comma = next.peek() == Some(",");
        if comma {
            next.consume(",")?;
        }
        if word_at(&next, 0, "and") && exception_item_starts(&next, 1) {
            next.consume("and")?;
            *cursor = next;
            closed_by_and = true;
            continue;
        }
        // `A, B, and C`: an item after a bare comma continues the serial
        // list tentatively; only the closing `and` commits it.
        if comma && exception_item_starts(&next, 0) {
            if serial.is_none() {
                serial = Some((cursor.clone(), changes.clone(), exceptions.clone()));
            }
            *cursor = next;
            closed_by_and = false;
            continue;
        }
        break;
    }
    if !closed_by_and && let Some((before, kept_changes, kept_exceptions)) = serial {
        // No `and` closed the comma-separated items: they belong to the
        // enclosing sentence, not to this exception list.
        *cursor = before;
        changes = kept_changes;
        exceptions = kept_exceptions;
    }
    let states_changes = changes.names_types_or_characteristics();
    exceptions.changes = states_changes.then_some(changes);
    cursor.require(
        exceptions.changes.is_some()
            || exceptions.not_legendary
            || exceptions.retains_this_ability
            || exceptions.no_mana_cost
            || !exceptions.entry_counters.is_empty(),
        "at least one copy exception",
    )?;
    Ok(exceptions)
}

/// One exception item: its subject (or the shared one of a later item) and
/// its verb phrase, recorded into `changes` and `exceptions`.
fn read_exception_item(
    cursor: &mut OracleTokenCursor<'_>,
    first: bool,
    number: TypeChangeNumber,
    changes: &mut BecomeTypesNode<()>,
    exceptions: &mut TokenCopyExceptionsNode,
) -> super::super::MachineResult<()> {
    cursor.enter("token.copy.except.item");
    if name_exception_at(cursor, 0) {
        return recognize_name_exception(cursor, changes);
    }
    let copula = if ["it's", "he's", "she's", "they're"]
        .iter()
        .any(|word| word_at(cursor, 0, word))
    {
        let raw = cursor.peek().expect("a contracted copula").to_string();
        cursor.consume(&raw)?;
        true
    } else {
        if let Some(width) = copy_subject_width(cursor, 0) {
            cursor.advance_to(cursor.position() + width)?;
        } else {
            cursor.require(!first, "a subject for the first copy exception")?;
        }
        false
    };
    if copula {
        recognize_copula_exception(cursor, number, changes, exceptions)?;
    } else if word_at(cursor, 0, "has") || word_at(cursor, 0, "have") {
        let raw = cursor.peek().expect("a possession verb").to_string();
        cursor.consume(&raw)?;
        if word_at(cursor, 0, "no") && word_at(cursor, 1, "mana") && word_at(cursor, 2, "cost") {
            cursor.enter("token.copy.except.no-mana-cost");
            cursor.require(!exceptions.no_mana_cost, "one `has no mana cost` exception")?;
            cursor.consume_phrase(&["no", "mana", "cost"])?;
            exceptions.no_mana_cost = true;
        } else if word_at(cursor, 0, "this") && word_at(cursor, 1, "ability") {
            cursor.enter("token.copy.except.this-ability");
            cursor.require(
                !exceptions.retains_this_ability,
                "one `has this ability` exception",
            )?;
            cursor.consume_phrase(&["this", "ability"])?;
            exceptions.retains_this_ability = true;
            // `has this ability and "..."`: the retention coordinated with a
            // granted list (CR 707.9b), the mirror of `has flying and this
            // ability`. Only a quoted ability or a keyword list item follows.
            if word_at(cursor, 0, "and") && {
                let mut item = cursor.clone();
                item.consume("and").is_ok()
                    && (quoted_ability_starts(&item)
                        || recognize_effect_owned_granted_ability_list(
                            &mut item,
                            GRANTED_OBJECT_TYPE_LINE,
                        )
                        .is_ok())
            } {
                cursor.enter("token.copy.except.this-ability.granted");
                cursor.consume("and")?;
                let list =
                    recognize_effect_owned_granted_ability_list(cursor, GRANTED_OBJECT_TYPE_LINE)?;
                changes.characteristics.keywords.extend(list.keywords);
                changes.characteristics.abilities.extend(list.abilities);
            }
        } else {
            // `has flying and this ability`: the granted list ends where the
            // coordinated `this ability` retention begins (CR 707.9b).
            let retained = (0..)
                .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
                .take_while(|(_, raw)| !matches!(*raw, "," | "." | ";"))
                .find(|(offset, raw)| {
                    raw.eq_ignore_ascii_case("and")
                        && word_at(cursor, offset + 1, "this")
                        && word_at(cursor, offset + 2, "ability")
                })
                .map(|(offset, _)| cursor.position() + offset);
            let list = match retained {
                Some(end) => cursor.bounded(end, |cursor| {
                    recognize_effect_owned_granted_ability_list(cursor, GRANTED_OBJECT_TYPE_LINE)
                })?,
                // The copy has the name its exceptions already stated: that
                // name in the quoted ability is the copy itself (CR 201.5).
                None => match changes.copy_name.clone() {
                    Some(name) => super::with_quoted_ability_holder_name(Some(&name), || {
                        recognize_effect_owned_granted_ability_list(
                            cursor,
                            GRANTED_OBJECT_TYPE_LINE,
                        )
                    })?,
                    None => recognize_effect_owned_granted_ability_list(
                        cursor,
                        GRANTED_OBJECT_TYPE_LINE,
                    )?,
                },
            };
            changes.characteristics.keywords.extend(list.keywords);
            changes.characteristics.abilities.extend(list.abilities);
            if retained.is_some() {
                cursor.enter("token.copy.except.this-ability");
                cursor.require(
                    !exceptions.retains_this_ability,
                    "one `has this ability` exception",
                )?;
                cursor.consume_phrase(&["and", "this", "ability"])?;
                exceptions.retains_this_ability = true;
            }
        }
    } else if word_at(cursor, 0, "isn't") || word_at(cursor, 0, "aren't") {
        let raw = cursor.peek().expect("a negated copula").to_string();
        cursor.consume(&raw)?;
        cursor.consume("legendary")?;
        cursor.require(!exceptions.not_legendary, "one `isn't legendary` exception")?;
        exceptions.not_legendary = true;
    } else if word_at(cursor, 0, "enters") || word_at(cursor, 0, "enter") {
        cursor.enter("token.copy.except.enters");
        cursor.consume(match number {
            TypeChangeNumber::Singular => "enters",
            TypeChangeNumber::Plural => "enter",
        })?;
        exceptions
            .entry_counters
            .push(recognize_copy_entry_counters(cursor)?);
    } else {
        cursor.enter("token.copy.except.copula");
        let raw = cursor
            .peek()
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| cursor.fail("a copy exception"))?;
        cursor.require(
            matches!(raw.as_str(), "is" | "are"),
            "a copy exception verb",
        )?;
        cursor.consume(&raw)?;
        recognize_copula_exception(cursor, number, changes, exceptions)?;
    }
    Ok(())
}

/// `with an additional KIND counter on it [if it's a CARD-TYPE]` after the
/// entry verb (CR 614.12): the shared entry counters, applied when the copy
/// has the stated card type as it enters.
fn recognize_copy_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
) -> super::super::MachineResult<CopyEntryCountersNode> {
    let counters = recognize_scaled_entry_counters(cursor)?;
    let mut card_type = None;
    if word_at(cursor, 0, "if") && word_at(cursor, 1, "it's") {
        use crate::oracle::characteristic_vocabulary::{AcceptedForms, lookup_card_type};
        cursor.enter("token.copy.except.enters.card-type");
        cursor.consume_phrase(&["if", "it's"])?;
        let article = cursor
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
            .map(str::to_string);
        let article = cursor.require_value(article, "`a` or `an` before the card type")?;
        cursor.consume(&article)?;
        let stated = cursor
            .peek()
            .and_then(|raw| lookup_card_type(raw, AcceptedForms::SingularOnly));
        card_type = Some(cursor.require_value(stated, "a card type of the copy")?);
        cursor.advance_to(cursor.position() + 1)?;
    }
    Ok(CopyEntryCountersNode {
        counters,
        card_type,
    })
}

/// The complement of a copula in an exception: `not legendary`, a base
/// power/toughness, colors, or type nouns in addition to the copy's types.
fn recognize_copula_exception(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
    changes: &mut BecomeTypesNode<()>,
    exceptions: &mut TokenCopyExceptionsNode,
) -> super::super::MachineResult<()> {
    cursor.enter("token.copy.except.complement");
    if word_at(cursor, 0, "not") && word_at(cursor, 1, "legendary") {
        cursor.consume_phrase(&["not", "legendary"])?;
        cursor.require(!exceptions.not_legendary, "one `not legendary` exception")?;
        exceptions.not_legendary = true;
        return Ok(());
    }
    let article = word_at(cursor, 0, "a") || word_at(cursor, 0, "an");
    if article {
        let raw = cursor.peek().expect("an article").to_string();
        cursor.consume(&raw)?;
    }
    // `it's legendary`, `he's a legendary Human`: supertypes the copy has in
    // addition to the copied ones (CR 205.4).
    let mut states_supertypes = false;
    while let Some(supertype) = cursor.peek().and_then(|raw| {
        crate::oracle::characteristic_vocabulary::lookup_supertype(
            raw,
            crate::oracle::characteristic_vocabulary::AcceptedForms::SingularOnly,
        )
    }) {
        cursor.enter("token.copy.except.supertype");
        cursor.require(
            !changes.supertypes.contains(&supertype),
            "one exception per supertype",
        )?;
        changes.supertypes.push(supertype);
        states_supertypes = true;
        cursor.advance_to(cursor.position() + 1)?;
    }
    let states_power_toughness = numeric_power_toughness_starts(cursor);
    if states_power_toughness {
        cursor.require(
            changes.base_power_toughness().is_none(),
            "one base power/toughness exception",
        )?;
        changes.power_toughness = Some(recognize_numeric_power_toughness(cursor)?);
    }
    if cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
        .is_some()
        || word_at(cursor, 0, "colorless")
    {
        cursor.require(changes.colors.is_none(), "one color exception")?;
        changes.colors = Some(recognize_color_complement(cursor)?);
    }
    let nouns_number = if article {
        TypeChangeNumber::Singular
    } else {
        number
    };
    if type_change_noun_at(cursor, 0, nouns_number) {
        cursor.require(
            changes.subtypes.is_empty() && changes.card_types.is_empty(),
            "one type exception",
        )?;
        let nouns = recognize_type_change_nouns(cursor, nouns_number)?;
        // `it's a 3/3 black Wraith with menace`, `a 1/1 white Spirit
        // creature with flying in addition to its other types`: abilities
        // the copy has, written after its type nouns (CR 707.9b).
        if word_at(cursor, 0, "with") {
            cursor.enter("token.copy.except.with");
            cursor.consume("with")?;
            let list =
                recognize_effect_owned_granted_ability_list(cursor, GRANTED_OBJECT_TYPE_LINE)?;
            changes.characteristics.keywords.extend(list.keywords);
            changes.characteristics.abilities.extend(list.abilities);
        }
        if !(word_at(cursor, 0, "in") && word_at(cursor, 1, "addition")) {
            // `except it's a 4/4 black Zombie`: without a retention clause
            // the stated creature types replace the copied creature types
            // and the card types are kept (CR 205.1a, 707.9b). A replaced
            // card type or land type has no copiable-value primitive.
            cursor.enter("token.copy.except.replacing-types");
            cursor.require(
                nouns.card_types.is_empty()
                    && !nouns.subtypes.is_empty()
                    && nouns
                        .subtypes
                        .iter()
                        .all(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_))),
                "creature types replacing the copied ones, or `in addition to its other types`",
            )?;
            changes.subtypes = nouns.subtypes;
            changes.retention = TypeChangeRetention::ReplacesSameClass;
            return Ok(());
        }
        cursor.enter("token.copy.except.retention");
        // A copy exception that adds types keeps the copied ones only when
        // the text says so.
        cursor.consume_phrase(&["in", "addition", "to"])?;
        consume_retention_possessive(cursor, number)?;
        cursor.consume("other")?;
        if word_at(cursor, 0, "colors") {
            // `in addition to its other colors and types` (CR 105.3): the
            // stated colors are added to the copied ones.
            cursor.enter("token.copy.except.retention.colors");
            cursor.require(changes.colors.is_some(), "stated colors the retention adds")?;
            cursor.consume_phrase(&["colors", "and"])?;
            changes.characteristics.colors_retained = true;
        } else if word_at(cursor, 0, "creature") {
            // `its other creature types` keeps the copied creature types: it
            // is the additive change only when every added noun is a
            // creature subtype (CR 205.3d).
            cursor.enter("token.copy.except.retention.creature-types");
            cursor.require(
                nouns.card_types.is_empty()
                    && !nouns.subtypes.is_empty()
                    && nouns
                        .subtypes
                        .iter()
                        .all(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_))),
                "only creature subtypes before `its other creature types`",
            )?;
            cursor.consume("creature")?;
        }
        cursor.consume("types")?;
        changes.subtypes = nouns.subtypes;
        changes.card_types = nouns.card_types;
        changes.retention = TypeChangeRetention::InAdditionToOtherTypes;
    } else {
        if states_supertypes && word_at(cursor, 0, "in") {
            // `it's legendary in addition to its other types`: the supertype
            // is added; the retention clause restates it (CR 205.4).
            cursor.enter("token.copy.except.supertype.retention");
            cursor.consume_phrase(&["in", "addition", "to"])?;
            consume_retention_possessive(cursor, number)?;
            cursor.consume_phrase(&["other", "types"])?;
        } else if changes.colors.is_some()
            && !states_power_toughness
            && word_at(cursor, 0, "in")
            && word_at(cursor, 1, "addition")
        {
            // `it's red in addition to its other colors` (CR 105.3).
            cursor.enter("token.copy.except.color.retention");
            cursor.consume_phrase(&["in", "addition", "to"])?;
            consume_retention_possessive(cursor, number)?;
            cursor.consume_phrase(&["other", "colors"])?;
            changes.characteristics.colors_retained = true;
        }
        cursor.require(
            changes.power_toughness.is_some() || changes.colors.is_some() || states_supertypes,
            "a power/toughness, color, supertype or type exception after the copula",
        )?;
        // `it's a 1/1`: the article belongs to the stated power/toughness;
        // an article before a color alone still needs its type nouns.
        cursor.require(
            !article || states_power_toughness,
            "type nouns after `a` or `an`",
        )?;
    }
    Ok(())
}

/// The possessive of `in addition to its other types`, agreeing with the
/// copy: `its`, or the gendered `his`/`her` of a named character's copy
/// (CR 201.5); `their` for plural copies.
fn consume_retention_possessive(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> super::super::MachineResult<()> {
    cursor.enter("token.copy.except.retention.possessive");
    let accepted: &[&str] = match number {
        TypeChangeNumber::Singular => &["its", "his", "her"],
        TypeChangeNumber::Plural => &["their"],
    };
    let raw = cursor
        .peek()
        .filter(|raw| accepted.iter().any(|word| raw.eq_ignore_ascii_case(word)))
        .ok_or_else(|| cursor.fail("a possessive agreeing with the copy"))?
        .to_string();
    cursor.consume(&raw)
}

impl<Subject> BecomeTypesNode<Subject> {
    /// Whether any copiable characteristic is stated.
    fn names_types_or_characteristics(&self) -> bool {
        !self.subtypes.is_empty()
            || !self.card_types.is_empty()
            || !self.supertypes.is_empty()
            || self.copy_name.is_some()
            || self.colors.is_some()
            || self.base_power_toughness().is_some()
            || !self.characteristics.keywords.is_empty()
            || !self.characteristics.abilities.is_empty()
    }
}
