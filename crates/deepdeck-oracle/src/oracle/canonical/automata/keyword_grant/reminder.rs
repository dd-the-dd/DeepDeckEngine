use crate::oracle::ability_catalog::{AbilityGrammarRole, lookup_registry};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, LandwalkWord, lookup_permanent_card_type,
};

use super::super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::super::{
    ActingSubject, GrantedKeyword, ObjectCardType, ObjectPredicate, ProtectionQuality,
    WardCostNode, recognize_ward_cost_sequence,
};
use super::KeywordAtomNode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeywordReminderNode {
    Parameterless,
    Ward,
    Protection,
}

#[derive(Clone, Copy)]
enum KeywordReminderSubjectContext<'a> {
    SelfObject,
    BoundCollection(&'a ObjectPredicate),
    /// The objects an effect grants the keyword to (or the tokens it
    /// creates with it), named by the pronoun that agrees with the effect's
    /// operand (`It can't be blocked ...`, `Attacking doesn't cause them to
    /// tap.`) or by the keyword's generic holder (`A creature with fear
    /// can't be blocked ...`).
    GrantedObjects {
        plural: bool,
        keyword: GrantedKeyword,
    },
}

#[derive(Clone, Copy)]
enum ParameterlessReminderSchema {
    SubjectPredicate {
        subject_type: ObjectCardType,
        predicate: &'static [&'static str],
    },
    Exact(&'static [&'static str]),
    /// An exact sentence with one object slot: `this creature` for the
    /// keyword's own holder, the agreeing pronoun for granted objects.
    ObjectSlot {
        prefix: &'static [&'static str],
        suffix: &'static [&'static str],
    },
    ExaltedModifier {
        prefix: &'static [&'static str],
        suffix: &'static [&'static str],
    },
    Indestructible,
    /// CR 702.14c reminder, validated against the keyword's own land subtype.
    Landwalk(LandwalkWord),
    Persist,
    /// CR 702.44a reminder: the counter kind follows the named subject type.
    Sunburst,
    Undying,
    /// CR 702.116a reminder: the attack trigger names the keyword's holder.
    Myriad,
}

fn keyword_registry_id(keyword: GrantedKeyword) -> Option<&'static str> {
    Some(match keyword {
        GrantedKeyword::Cascade => "cascade",
        GrantedKeyword::Changeling => "changeling",
        GrantedKeyword::Convoke => "convoke",
        GrantedKeyword::Deathtouch => "deathtouch",
        GrantedKeyword::Defender => "defender",
        GrantedKeyword::Devoid => "devoid",
        GrantedKeyword::DoubleStrike => "double-strike",
        GrantedKeyword::Exalted => "exalted",
        GrantedKeyword::Fear => "fear",
        GrantedKeyword::FirstStrike => "first-strike",
        GrantedKeyword::Flanking => "flanking",
        GrantedKeyword::Flash => "flash",
        GrantedKeyword::Flying => "flying",
        GrantedKeyword::Fuse => "fuse",
        GrantedKeyword::Haste => "haste",
        GrantedKeyword::Hexproof => "hexproof",
        GrantedKeyword::Horsemanship => "horsemanship",
        GrantedKeyword::Improvise => "improvise",
        GrantedKeyword::Indestructible => "indestructible",
        GrantedKeyword::Infect => "infect",
        GrantedKeyword::Intimidate => "intimidate",
        GrantedKeyword::Landwalk(_) => "landwalk",
        GrantedKeyword::Lifelink => "lifelink",
        GrantedKeyword::Menace => "menace",
        GrantedKeyword::Myriad => "myriad",
        GrantedKeyword::Prowess => "prowess",
        GrantedKeyword::Persist => "persist",
        GrantedKeyword::Reach => "reach",
        GrantedKeyword::Shadow => "shadow",
        GrantedKeyword::Shroud => "shroud",
        GrantedKeyword::Skulk => "skulk",
        GrantedKeyword::SplitSecond => "split-second",
        GrantedKeyword::Storm => "storm",
        GrantedKeyword::Sunburst => "sunburst",
        GrantedKeyword::Trample => "trample",
        GrantedKeyword::UmbraArmor => "umbra-armor",
        GrantedKeyword::Undying => "undying",
        GrantedKeyword::Vigilance => "vigilance",
        GrantedKeyword::Wither => "wither",
        _ => return None,
    })
}

fn catalog_registers_reminder(canonical_id: &str) -> bool {
    lookup_registry(canonical_id).is_some_and(|entry| {
        entry
            .grammar
            .iter()
            .any(|grammar| grammar.role == AbilityGrammarRole::Reminder)
    })
}

fn parameterless_reminder_schema(keyword: GrantedKeyword) -> Option<ParameterlessReminderSchema> {
    Some(match keyword {
        GrantedKeyword::Cascade => ParameterlessReminderSchema::Exact(&[
            "When", "you", "cast", "this", "spell", ",", "exile", "cards", "from", "the", "top",
            "of", "your", "library", "until", "you", "exile", "a", "nonland", "card", "that",
            "costs", "less", ".", "You", "may", "cast", "it", "without", "paying", "its", "mana",
            "cost", ".", "Put", "the", "exiled", "cards", "on", "the", "bottom", "in", "a",
            "random", "order", ".",
        ]),
        GrantedKeyword::Changeling => ParameterlessReminderSchema::Exact(&[
            "This", "card", "is", "every", "creature", "type", ".",
        ]),
        // CR 702.51a.
        GrantedKeyword::Convoke => ParameterlessReminderSchema::Exact(&[
            "Your",
            "creatures",
            "can",
            "help",
            "cast",
            "this",
            "spell",
            ".",
            "Each",
            "creature",
            "you",
            "tap",
            "while",
            "casting",
            "this",
            "spell",
            "pays",
            "for",
            "{1}",
            "or",
            "one",
            "mana",
            "of",
            "that",
            "creature's",
            "color",
            ".",
        ]),
        // CR 702.25a.
        GrantedKeyword::Flanking => ParameterlessReminderSchema::Exact(&[
            "Whenever", "a", "creature", "without", "flanking", "blocks", "this", "creature", ",",
            "the", "blocking", "creature", "gets", "-1/-1", "until", "end", "of", "turn", ".",
        ]),
        // CR 702.126a.
        GrantedKeyword::Improvise => ParameterlessReminderSchema::Exact(&[
            "Your",
            "artifacts",
            "can",
            "help",
            "cast",
            "this",
            "spell",
            ".",
            "Each",
            "artifact",
            "you",
            "tap",
            "after",
            "you're",
            "done",
            "activating",
            "mana",
            "abilities",
            "pays",
            "for",
            "{1}",
            ".",
        ]),
        // CR 702.80a.
        GrantedKeyword::Wither => ParameterlessReminderSchema::Exact(&[
            "This",
            "deals",
            "damage",
            "to",
            "creatures",
            "in",
            "the",
            "form",
            "of",
            "-1/-1",
            "counters",
            ".",
        ]),
        GrantedKeyword::Deathtouch => ParameterlessReminderSchema::Exact(&[
            "Any", "amount", "of", "damage", "this", "deals", "to", "a", "creature", "is",
            "enough", "to", "destroy", "it", ".",
        ]),
        GrantedKeyword::Defender => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &["can't", "attack", "."],
        },
        GrantedKeyword::DoubleStrike => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "deals",
                "both",
                "first-strike",
                "and",
                "regular",
                "combat",
                "damage",
                ".",
            ],
        },
        GrantedKeyword::Exalted => ParameterlessReminderSchema::ExaltedModifier {
            prefix: &[
                "Whenever", "a", "creature", "you", "control", "attacks", "alone", ",", "that",
                "creature", "gets",
            ],
            suffix: &["until", "end", "of", "turn", "."],
        },
        GrantedKeyword::Fear => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "except",
                "by",
                "artifact",
                "creatures",
                "and/or",
                "black",
                "creatures",
                ".",
            ],
        },
        GrantedKeyword::Flying => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "except",
                "by",
                "creatures",
                "with",
                "flying",
                "or",
                "reach",
                ".",
            ],
        },
        GrantedKeyword::Horsemanship => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "except",
                "by",
                "creatures",
                "with",
                "horsemanship",
                ".",
            ],
        },
        GrantedKeyword::Infect => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "deals",
                "damage",
                "to",
                "creatures",
                "in",
                "the",
                "form",
                "of",
                "-1/-1",
                "counters",
                "and",
                "to",
                "players",
                "in",
                "the",
                "form",
                "of",
                "poison",
                "counters",
                ".",
            ],
        },
        GrantedKeyword::Intimidate => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "except",
                "by",
                "artifact",
                "creatures",
                "and/or",
                "creatures",
                "that",
                "share",
                "a",
                "color",
                "with",
                "it",
                ".",
            ],
        },
        GrantedKeyword::Shadow => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can",
                "block",
                "or",
                "be",
                "blocked",
                "by",
                "only",
                "creatures",
                "with",
                "shadow",
                ".",
            ],
        },
        GrantedKeyword::Shroud => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "the",
                "target",
                "of",
                "spells",
                "or",
                "abilities",
                ".",
            ],
        },
        GrantedKeyword::Skulk => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "by",
                "creatures",
                "with",
                "greater",
                "power",
                ".",
            ],
        },
        GrantedKeyword::Landwalk(word) => ParameterlessReminderSchema::Landwalk(word),
        GrantedKeyword::Undying => ParameterlessReminderSchema::Undying,
        GrantedKeyword::FirstStrike => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "deals",
                "combat",
                "damage",
                "before",
                "creatures",
                "without",
                "first",
                "strike",
                ".",
            ],
        },
        GrantedKeyword::Flash => ParameterlessReminderSchema::Exact(&[
            "You", "may", "cast", "this", "spell", "any", "time", "you", "could", "cast", "an",
            "instant", ".",
        ]),
        GrantedKeyword::Haste => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can", "attack", "and", "{T}", "as", "soon", "as", "it", "comes", "under", "your",
                "control", ".",
            ],
        },
        GrantedKeyword::Hexproof => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "the",
                "target",
                "of",
                "spells",
                "or",
                "abilities",
                "your",
                "opponents",
                "control",
                ".",
            ],
        },
        GrantedKeyword::Indestructible => ParameterlessReminderSchema::Indestructible,
        GrantedKeyword::Lifelink => ParameterlessReminderSchema::Exact(&[
            "Damage", "dealt", "by", "this", "creature", "also", "causes", "you", "to", "gain",
            "that", "much", "life", ".",
        ]),
        GrantedKeyword::Menace => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can't",
                "be",
                "blocked",
                "except",
                "by",
                "two",
                "or",
                "more",
                "creatures",
                ".",
            ],
        },
        GrantedKeyword::Prowess => ParameterlessReminderSchema::Exact(&[
            "Whenever",
            "you",
            "cast",
            "a",
            "noncreature",
            "spell",
            ",",
            "this",
            "creature",
            "gets",
            "+1/+1",
            "until",
            "end",
            "of",
            "turn",
            ".",
        ]),
        GrantedKeyword::Persist => ParameterlessReminderSchema::Persist,
        GrantedKeyword::Sunburst => ParameterlessReminderSchema::Sunburst,
        GrantedKeyword::Myriad => ParameterlessReminderSchema::Myriad,
        GrantedKeyword::Reach => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &["can", "block", "creatures", "with", "flying", "."],
        },
        GrantedKeyword::Trample => ParameterlessReminderSchema::SubjectPredicate {
            subject_type: ObjectCardType::Creature,
            predicate: &[
                "can",
                "deal",
                "excess",
                "combat",
                "damage",
                "to",
                "the",
                "player",
                "or",
                "planeswalker",
                "it's",
                "attacking",
                ".",
            ],
        },
        GrantedKeyword::Storm => ParameterlessReminderSchema::Exact(&[
            "When", "you", "cast", "this", "spell", ",", "copy", "it", "for", "each", "spell",
            "cast", "before", "it", "this", "turn", ".", "You", "may", "choose", "new", "targets",
            "for", "the", "copies", ".",
        ]),
        // CR 702.61a; the printed reminder says "spells", the rule "other spells".
        GrantedKeyword::SplitSecond => ParameterlessReminderSchema::Exact(&[
            "As",
            "long",
            "as",
            "this",
            "spell",
            "is",
            "on",
            "the",
            "stack",
            ",",
            "players",
            "can't",
            "cast",
            "spells",
            "or",
            "activate",
            "abilities",
            "that",
            "aren't",
            "mana",
            "abilities",
            ".",
        ]),
        GrantedKeyword::Devoid => {
            ParameterlessReminderSchema::Exact(&["This", "card", "has", "no", "color", "."])
        }
        // CR 702.102a.
        GrantedKeyword::Fuse => ParameterlessReminderSchema::Exact(&[
            "You", "may", "cast", "one", "or", "both", "halves", "of", "this", "card", "from",
            "your", "hand", ".",
        ]),
        GrantedKeyword::UmbraArmor => ParameterlessReminderSchema::Exact(&[
            "If",
            "enchanted",
            "creature",
            "would",
            "be",
            "destroyed",
            ",",
            "instead",
            "remove",
            "all",
            "damage",
            "from",
            "it",
            "and",
            "destroy",
            "this",
            "Aura",
            ".",
        ]),
        GrantedKeyword::Vigilance => ParameterlessReminderSchema::ObjectSlot {
            prefix: &["Attacking", "doesn't", "cause"],
            suffix: &["to", "tap", "."],
        },
        _ => return None,
    })
}

/// Further printed wordings of the same reminder (pronoun and printing
/// variants). Each is validated exactly; the primary schema is tried first.
fn parameterless_reminder_variants(
    keyword: GrantedKeyword,
) -> &'static [ParameterlessReminderSchema] {
    macro_rules! creature_predicate {
        ($($token:literal),+ $(,)?) => {
            ParameterlessReminderSchema::SubjectPredicate {
                subject_type: ObjectCardType::Creature,
                predicate: &[$($token),+],
            }
        };
    }
    macro_rules! trample_target {
        ($pronoun:literal) => {
            creature_predicate!(
                "can",
                "deal",
                "excess",
                "combat",
                "damage",
                "to",
                "the",
                "player",
                $pronoun,
                "attacking",
                "."
            )
        };
    }
    match keyword {
        // CR 702.40a: printings of an untargeted spell omit the retarget clause.
        GrantedKeyword::Storm => &[ParameterlessReminderSchema::Exact(&[
            "When", "you", "cast", "this", "spell", ",", "copy", "it", "for", "each", "spell",
            "cast", "before", "it", "this", "turn", ".",
        ])],
        GrantedKeyword::Flash => &[ParameterlessReminderSchema::Exact(&[
            "You", "may", "cast", "this", "card", "any", "time", "you", "could", "cast", "an",
            "instant", ".",
        ])],
        GrantedKeyword::Haste => &[
            creature_predicate!(
                "can", "attack", "and", "{T}", "as", "soon", "as", "he", "comes", "under", "your",
                "control", "."
            ),
            creature_predicate!(
                "can", "attack", "as", "soon", "as", "it", "comes", "under", "your", "control", "."
            ),
        ],
        GrantedKeyword::Trample => &[
            trample_target!("it's"),
            trample_target!("he's"),
            trample_target!("she's"),
            trample_target!("they're"),
        ],
        _ => &[],
    }
}

fn consume_exact_tokens(
    cursor: &mut OracleTokenCursor<'_>,
    expected: &[&str],
) -> MachineResult<()> {
    for token in expected {
        cursor.consume(token)?;
    }
    Ok(())
}

fn consume_fixed_counter_value(
    cursor: &mut OracleTokenCursor<'_>,
    expected: &str,
    expectation: &str,
) -> MachineResult<()> {
    cursor.require(
        cursor
            .peek_token()
            .is_some_and(|token| token.token_type == "counterValue"),
        "counterValue",
    )?;
    cursor.require(cursor.peek() == Some(expected), expectation)?;
    cursor.consume_type("counterValue")?;
    Ok(())
}

/// `granted_pronoun` names granted objects (`it` / `them`, by plurality)
/// instead of the keyword's own holder (`this PERMANENT`).
fn recognize_indestructible_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    granted_pronoun: Option<bool>,
) -> MachineResult<()> {
    cursor.enter("keyword.indestructible.reminder.damage-or-effects");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("damage"))
    {
        cursor.consume_phrase(&["Damage", "and"])?;
    }
    cursor.enter("keyword.indestructible.reminder.destroy-rule");
    consume_exact_tokens(
        cursor,
        &[
            "Effects", "that", "say", "\"", "destroy", "\"", "don't", "destroy",
        ],
    )?;
    cursor.enter("keyword.indestructible.reminder.subject");
    if let Some(plural) = granted_pronoun {
        cursor.consume(if plural { "them" } else { "it" })?;
    } else {
        cursor.consume("this")?;
        let subject = cursor.peek().ok_or_else(|| {
            cursor.fail("a singular permanent type in the Indestructible reminder")
        })?;
        cursor.require(
            lookup_permanent_card_type(subject, AcceptedForms::SingularOnly).is_some(),
            "a singular permanent type in the Indestructible reminder",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("keyword.indestructible.reminder.terminator");
    cursor.consume(".")?;
    // Printed second sentence about zero toughness; both observed wordings
    // are registered and anything else fails at the closing parenthesis.
    // Its singular pronouns describe one object.
    if cursor.peek() == Some("If") && granted_pronoun != Some(true) {
        cursor.enter("keyword.indestructible.reminder.zero-toughness");
        consume_exact_tokens(
            cursor,
            &["If", "its", "toughness", "is", "0", "or", "less", ","],
        )?;
        if cursor.peek() == Some("it's") {
            consume_exact_tokens(
                cursor,
                &[
                    "it's",
                    "still",
                    "put",
                    "into",
                    "its",
                    "owner's",
                    "graveyard",
                    ".",
                ],
            )?;
        } else {
            consume_exact_tokens(cursor, &["it", "still", "dies", "."])?;
        }
    }
    Ok(())
}

/// `[This creature | They] can't be blocked as long as defending player
/// controls a[n] SUBTYPE.` The land subtype is the keyword's own parameter;
/// a reminder naming another type is an explicit failure.
fn recognize_landwalk_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    word: LandwalkWord,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.landwalk.reminder.subject");
    match context {
        KeywordReminderSubjectContext::SelfObject
        | KeywordReminderSubjectContext::GrantedObjects { .. } => {
            recognize_reminder_subject(cursor, ObjectCardType::Creature, context)?;
        }
        KeywordReminderSubjectContext::BoundCollection(predicate) => {
            cursor.consume("They")?;
            cursor.require(
                collection_implies_type(predicate, ObjectCardType::Creature),
                "a reminder subject implied by every object in the bound collection",
            )?;
        }
    }
    cursor.enter("keyword.landwalk.reminder.restriction");
    consume_exact_tokens(
        cursor,
        &[
            "can't",
            "be",
            "blocked",
            "as",
            "long",
            "as",
            "defending",
            "player",
            "controls",
        ],
    )?;
    cursor.enter("keyword.landwalk.reminder.land-type");
    let article = if word.subtype.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    };
    cursor.consume(article)?;
    cursor.require(
        cursor.peek() == Some(word.subtype),
        "the land subtype named by the landwalk keyword",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.landwalk.reminder.terminator");
    cursor.consume(".")
}

/// The CR 702.14c reminder of a qualified landwalk: `[This creature |
/// They] can't be blocked as long as defending player controls a nonbasic
/// land.` The land is the keyword's own predicate, rendered with its
/// article; a reminder naming another land is an explicit failure.
fn recognize_qualified_landwalk_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    node: &super::QualifiedLandwalkNode,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.landwalk-qualified.reminder.subject");
    match context {
        KeywordReminderSubjectContext::SelfObject
        | KeywordReminderSubjectContext::GrantedObjects { .. } => {
            recognize_reminder_subject(cursor, ObjectCardType::Creature, context)?;
        }
        KeywordReminderSubjectContext::BoundCollection(predicate) => {
            cursor.consume("They")?;
            cursor.require(
                collection_implies_type(predicate, ObjectCardType::Creature),
                "a reminder subject implied by every object in the bound collection",
            )?;
        }
    }
    cursor.enter("keyword.landwalk-qualified.reminder.restriction");
    consume_exact_tokens(
        cursor,
        &[
            "can't",
            "be",
            "blocked",
            "as",
            "long",
            "as",
            "defending",
            "player",
            "controls",
        ],
    )?;
    cursor.enter("keyword.landwalk-qualified.reminder.land");
    for word in node.reminder_land_words() {
        cursor.require(
            cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case(&word)),
            "the land the qualified landwalk keyword names",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("keyword.landwalk-qualified.reminder.terminator");
    cursor.consume(".")
}

fn recognize_persist_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.persist.reminder.condition");
    consume_exact_tokens(
        cursor,
        &[
            "When", "this", "creature", "dies", ",", "if", "it", "had", "no",
        ],
    )?;
    cursor.enter("keyword.persist.reminder.condition-counter");
    consume_fixed_counter_value(cursor, "-1/-1", "the Persist -1/-1 condition counter")?;
    cursor.enter("keyword.persist.reminder.return");
    consume_exact_tokens(
        cursor,
        &[
            "counters",
            "on",
            "it",
            ",",
            "return",
            "it",
            "to",
            "the",
            "battlefield",
            "under",
            "its",
            "owner's",
            "control",
            "with",
            "a",
        ],
    )?;
    cursor.enter("keyword.persist.reminder.return-counter");
    consume_fixed_counter_value(cursor, "-1/-1", "the Persist -1/-1 return counter")?;
    cursor.enter("keyword.persist.reminder.terminator");
    consume_exact_tokens(cursor, &["counter", "on", "it", "."])
}

fn recognize_undying_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.undying.reminder.condition");
    consume_exact_tokens(
        cursor,
        &[
            "When", "this", "creature", "dies", ",", "if", "it", "had", "no",
        ],
    )?;
    cursor.enter("keyword.undying.reminder.condition-counter");
    consume_fixed_counter_value(cursor, "+1/+1", "the Undying +1/+1 condition counter")?;
    cursor.enter("keyword.undying.reminder.return");
    consume_exact_tokens(
        cursor,
        &[
            "counters",
            "on",
            "it",
            ",",
            "return",
            "it",
            "to",
            "the",
            "battlefield",
            "under",
            "its",
            "owner's",
            "control",
            "with",
            "a",
        ],
    )?;
    cursor.enter("keyword.undying.reminder.return-counter");
    consume_fixed_counter_value(cursor, "+1/+1", "the Undying +1/+1 return counter")?;
    cursor.enter("keyword.undying.reminder.terminator");
    consume_exact_tokens(cursor, &["counter", "on", "it", "."])
}

/// `This PERMANENT_TYPE enters with a COUNTER counter on it for each color of
/// mana spent to cast it.` CR 702.44a: a creature subject names a +1/+1
/// counter and every other permanent type names a charge counter; a reminder
/// pairing a subject with the other counter kind is an explicit failure.
fn recognize_sunburst_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.sunburst.reminder.subject");
    cursor.consume("This")?;
    let subject = cursor
        .peek()
        .and_then(|raw| lookup_permanent_card_type(raw, AcceptedForms::SingularOnly))
        .ok_or_else(|| cursor.fail("a singular permanent type in the Sunburst reminder"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.sunburst.reminder.entry");
    consume_exact_tokens(cursor, &["enters", "with", "a"])?;
    cursor.enter("keyword.sunburst.reminder.counter");
    if subject == ObjectCardType::Creature {
        consume_fixed_counter_value(cursor, "+1/+1", "the Sunburst +1/+1 counter of a creature")?;
    } else {
        cursor.consume("charge")?;
    }
    cursor.enter("keyword.sunburst.reminder.count");
    consume_exact_tokens(
        cursor,
        &[
            "counter", "on", "it", "for", "each", "color", "of", "mana", "spent", "to", "cast",
            "it", ".",
        ],
    )
}

/// CR 702.116a: `Whenever HOLDER attacks, for each opponent other than
/// defending player, you may create a token copy that's tapped and
/// attacking that player or a planeswalker they control. Exile the tokens at
/// end of combat.` The holder is the keyword's own creature (`this
/// creature`), the pronoun of the one object an effect grants it to (`it`),
/// or the generic holder of a granted or collection keyword (`a creature
/// with myriad`).
fn recognize_myriad_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.myriad.reminder.trigger");
    cursor.consume("Whenever")?;
    cursor.enter("keyword.myriad.reminder.holder");
    let generic_holder = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("a"));
    match context {
        KeywordReminderSubjectContext::SelfObject => {
            cursor.consume_phrase(&["this", "creature"])?;
        }
        KeywordReminderSubjectContext::GrantedObjects { plural, keyword } => {
            if generic_holder {
                recognize_generic_keyword_holder(cursor, ObjectCardType::Creature, keyword)?;
            } else {
                cursor.require(
                    !plural,
                    "`a creature with myriad` naming plural granted objects",
                )?;
                cursor.consume("it")?;
            }
        }
        KeywordReminderSubjectContext::BoundCollection(predicate) => {
            cursor.consume_phrase(&["a", "creature", "with", "myriad"])?;
            cursor.enter("keyword.myriad.reminder.holder-binding");
            cursor.require(
                collection_implies_type(predicate, ObjectCardType::Creature),
                "a reminder subject implied by every object in the bound collection",
            )?;
        }
    }
    cursor.enter("keyword.myriad.reminder.copies");
    consume_exact_tokens(
        cursor,
        &[
            "attacks",
            ",",
            "for",
            "each",
            "opponent",
            "other",
            "than",
            "defending",
            "player",
            ",",
            "you",
            "may",
            "create",
            "a",
            "token",
            "copy",
            "that's",
            "tapped",
            "and",
            "attacking",
            "that",
            "player",
            "or",
            "a",
            "planeswalker",
            "they",
            "control",
            ".",
        ],
    )?;
    cursor.enter("keyword.myriad.reminder.exile");
    consume_exact_tokens(
        cursor,
        &["Exile", "the", "tokens", "at", "end", "of", "combat", "."],
    )
}

/// A bound reminder noun must hold for every branch of its antecedent.
/// Negative adjectives do not establish a positive nominal identity.
fn collection_implies_type(predicate: &ObjectPredicate, card_type: ObjectCardType) -> bool {
    match predicate {
        ObjectPredicate::CardType(actual) => *actual == card_type,
        ObjectPredicate::Intersection(operands) => operands
            .iter()
            .any(|operand| collection_implies_type(operand, card_type)),
        ObjectPredicate::Union(operands) => {
            !operands.is_empty()
                && operands
                    .iter()
                    .all(|operand| collection_implies_type(operand, card_type))
        }
        _ => false,
    }
}

/// Resolves a typed reminder subject against the parent's transient binding;
/// the remainder is still consumed by the registered keyword predicate schema.
fn recognize_reminder_subject(
    cursor: &mut OracleTokenCursor<'_>,
    subject_type: ObjectCardType,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.subject");
    match context {
        KeywordReminderSubjectContext::SelfObject => {
            // Preserve the established inline reminder diagnostic contract.
            cursor.enter("keyword.reminder.body");
            cursor.consume("This")?;
            let noun = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a singular reminder subject"))?;
            cursor.require(
                lookup_permanent_card_type(noun, AcceptedForms::SingularOnly) == Some(subject_type),
                "the registered singular keyword reminder subject",
            )?;
        }
        KeywordReminderSubjectContext::BoundCollection(predicate) => {
            cursor.consume_phrase(&["each", "of", "those"])?;
            let noun = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a plural reminder subject"))?;
            cursor.require(
                lookup_permanent_card_type(noun, AcceptedForms::SingularOrPlural)
                    == Some(subject_type)
                    && lookup_permanent_card_type(noun, AcceptedForms::SingularOnly).is_none(),
                "the registered plural keyword reminder subject",
            )?;
            cursor.enter("keyword.reminder.subject.binding");
            cursor.require(
                collection_implies_type(predicate, subject_type),
                "a reminder subject implied by every object in the bound collection",
            )?;
        }
        KeywordReminderSubjectContext::GrantedObjects { plural, keyword } => {
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("a"))
            {
                return recognize_generic_keyword_holder(cursor, subject_type, keyword);
            }
            cursor.enter("keyword.reminder.subject.pronoun");
            return cursor.consume(if plural { "They" } else { "It" });
        }
    }
    cursor.advance_to(cursor.position() + 1)?;
    Ok(())
}

/// `A creature with KEYWORD`: the generic holder of the keyword the
/// reminder explains (CR 702), whatever object the effect grants it to.
fn recognize_generic_keyword_holder(
    cursor: &mut OracleTokenCursor<'_>,
    subject_type: ObjectCardType,
    keyword: GrantedKeyword,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.subject.holder");
    cursor.consume("A")?;
    let noun = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a singular reminder subject"))?;
    cursor.require(
        lookup_permanent_card_type(noun, AcceptedForms::SingularOnly) == Some(subject_type),
        "the registered singular keyword reminder subject",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume("with")?;
    cursor.enter("keyword.reminder.subject.holder-keyword");
    let canonical_id = keyword_registry_id(keyword)
        .ok_or_else(|| cursor.fail("a registered reminder grammar for this keyword"))?;
    for word in canonical_id.split('-') {
        cursor.consume(word)?;
    }
    Ok(())
}

/// The object slot of a reminder sentence: the keyword's own holder
/// (`this creature`) or the pronoun agreeing with the granted objects.
fn recognize_reminder_object_slot(
    cursor: &mut OracleTokenCursor<'_>,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.object");
    match context {
        KeywordReminderSubjectContext::SelfObject => cursor.consume_phrase(&["this", "creature"]),
        KeywordReminderSubjectContext::GrantedObjects { plural, .. } => {
            cursor.consume(if plural { "them" } else { "it" })
        }
        KeywordReminderSubjectContext::BoundCollection(_) => {
            Err(cursor.fail("a registered reminder predicate with a bound collection subject"))
        }
    }
}

fn recognize_parameterless_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: GrantedKeyword,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<KeywordReminderNode> {
    let canonical_id = keyword_registry_id(keyword)
        .ok_or_else(|| cursor.fail("a registered reminder grammar for this keyword"))?;
    cursor.enter("keyword.reminder.catalog");
    cursor.require(
        catalog_registers_reminder(canonical_id),
        "a keyword catalog entry with reminder grammar",
    )?;
    let primary = parameterless_reminder_schema(keyword)
        .ok_or_else(|| cursor.fail("a supported token reminder schema for this keyword"))?;
    let checkpoint = cursor.checkpoint();
    let mut best_failure: Option<MachineFailure> = None;
    for (index, schema) in std::iter::once(primary)
        .chain(parameterless_reminder_variants(keyword).iter().copied())
        .enumerate()
    {
        if index > 0 {
            cursor.rollback(checkpoint);
        }
        match recognize_reminder_schema(cursor, schema, context) {
            Ok(()) => return Ok(KeywordReminderNode::Parameterless),
            Err(failure) => {
                if best_failure
                    .as_ref()
                    .is_none_or(|best| failure.token_index > best.token_index)
                {
                    best_failure = Some(failure);
                }
            }
        }
    }
    Err(best_failure.expect("the primary schema always runs"))
}

fn recognize_reminder_schema(
    cursor: &mut OracleTokenCursor<'_>,
    schema: ParameterlessReminderSchema,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.body");
    match schema {
        ParameterlessReminderSchema::SubjectPredicate {
            subject_type,
            predicate,
        } => {
            recognize_reminder_subject(cursor, subject_type, context)?;
            cursor.enter("keyword.reminder.body");
            consume_exact_tokens(cursor, predicate)?;
        }
        ParameterlessReminderSchema::Exact(expected) => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            consume_exact_tokens(cursor, expected)?;
        }
        ParameterlessReminderSchema::ObjectSlot { prefix, suffix } => {
            consume_exact_tokens(cursor, prefix)?;
            recognize_reminder_object_slot(cursor, context)?;
            cursor.enter("keyword.reminder.body");
            consume_exact_tokens(cursor, suffix)?;
        }
        ParameterlessReminderSchema::ExaltedModifier { prefix, suffix } => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            consume_exact_tokens(cursor, prefix)?;
            cursor.enter("keyword.exalted.reminder.modifier");
            cursor.require(
                cursor
                    .peek_token()
                    .is_some_and(|token| token.token_type == "counterValue"),
                "counterValue",
            )?;
            cursor.require(cursor.peek() == Some("+1/+1"), "the Exalted +1/+1 modifier")?;
            cursor.consume_type("counterValue")?;
            cursor.enter("keyword.reminder.body");
            consume_exact_tokens(cursor, suffix)?;
        }
        ParameterlessReminderSchema::Indestructible => {
            let granted_pronoun = match context {
                KeywordReminderSubjectContext::SelfObject => None,
                KeywordReminderSubjectContext::GrantedObjects { plural, .. } => Some(plural),
                KeywordReminderSubjectContext::BoundCollection(_) => {
                    return Err(cursor
                        .fail("a registered reminder predicate with a bound collection subject"));
                }
            };
            recognize_indestructible_reminder(cursor, granted_pronoun)?;
        }
        ParameterlessReminderSchema::Landwalk(word) => {
            recognize_landwalk_reminder(cursor, word, context)?;
        }
        ParameterlessReminderSchema::Persist => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_persist_reminder(cursor)?;
        }
        ParameterlessReminderSchema::Undying => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_undying_reminder(cursor)?;
        }
        ParameterlessReminderSchema::Sunburst => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_sunburst_reminder(cursor)?;
        }
        ParameterlessReminderSchema::Myriad => recognize_myriad_reminder(cursor, context)?,
    }
    Ok(())
}

fn recognize_ward_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    printed_cost: &WardCostNode,
) -> MachineResult<KeywordReminderNode> {
    cursor.enter("keyword.reminder.catalog");
    cursor.require(
        catalog_registers_reminder("ward"),
        "a Ward catalog entry with reminder grammar",
    )?;
    cursor.enter("keyword.ward.reminder.trigger");
    cursor.consume_phrase(&["Whenever", "this"])?;
    cursor.enter("keyword.ward.reminder.subject");
    let subject = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a singular permanent type in the Ward reminder"))?;
    cursor.require(
        lookup_permanent_card_type(subject, AcceptedForms::SingularOnly).is_some(),
        "a singular permanent type in the Ward reminder",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.ward.reminder.targeting");
    cursor.consume_phrase(&[
        "becomes", "the", "target", "of", "a", "spell", "or", "ability", "an", "opponent",
        "controls", ",", "counter", "it", "unless", "that", "player",
    ])?;
    cursor.enter("keyword.ward.reminder.cost");
    // The same cost grammar as the printed cost, conjugated for the payer.
    let reminder_cost = recognize_ward_cost_sequence(cursor, ActingSubject::THIRD_SINGULAR)?;
    cursor.enter("keyword.ward.reminder.cost-match");
    cursor.require(
        printed_cost.same_cost(&reminder_cost),
        "a reminder cost equal to the printed Ward cost",
    )?;
    cursor.enter("keyword.ward.reminder.terminator");
    cursor.consume(".")?;
    Ok(KeywordReminderNode::Ward)
}

/// CR 702.16b-e reminder of a color protection:
/// `This PERMANENT can't be blocked, targeted, dealt damage, [enchanted, or
/// equipped | or enchanted] by anything COLOR (or COLOR)*.` The colors must be
/// exactly the printed qualities, in printed order.
fn recognize_protection_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    qualities: &[ProtectionQuality],
) -> MachineResult<KeywordReminderNode> {
    cursor.enter("keyword.reminder.catalog");
    cursor.require(
        catalog_registers_reminder("protection"),
        "a Protection catalog entry with reminder grammar",
    )?;
    cursor.enter("keyword.protection.reminder.subject");
    cursor.consume("This")?;
    let subject = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a singular permanent type in the Protection reminder"))?;
    cursor.require(
        lookup_permanent_card_type(subject, AcceptedForms::SingularOnly).is_some(),
        "a singular permanent type in the Protection reminder",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.protection.reminder.restrictions");
    cursor.consume_phrase(&[
        "can't", "be", "blocked", ",", "targeted", ",", "dealt", "damage", ",",
    ])?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("enchanted"))
    {
        cursor.consume_phrase(&["enchanted", ",", "or", "equipped"])?;
    } else {
        cursor.consume_phrase(&["or", "enchanted"])?;
    }
    cursor.enter("keyword.protection.reminder.quality");
    cursor.consume_phrase(&["by", "anything"])?;
    for (index, quality) in qualities.iter().enumerate() {
        if index > 0 {
            cursor.consume("or")?;
        }
        let ProtectionQuality::Color(color) = quality else {
            return Err(cursor.fail("a color protection quality described by the reminder"));
        };
        cursor.consume(color.oracle_name())?;
    }
    cursor.enter("keyword.protection.reminder.terminator");
    cursor.consume(".")?;
    Ok(KeywordReminderNode::Protection)
}

/// Consumes no tokens when an atom has no reminder. Once `(` is seen, this
/// child commits and validates the registered reminder schema for that exact
/// keyword atom. Parentheses are therefore never discarded as arbitrary text.
pub(super) fn recognize_optional_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: &KeywordAtomNode,
) -> MachineResult<Option<KeywordReminderNode>> {
    recognize_optional_keyword_reminder_in_context(
        cursor,
        keyword,
        KeywordReminderSubjectContext::SelfObject,
    )
}

fn recognize_optional_keyword_reminder_in_context(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: &KeywordAtomNode,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<Option<KeywordReminderNode>> {
    cursor.enter("keyword.reminder.optional");
    if cursor.peek() != Some("(") {
        return Ok(None);
    }
    cursor.enter("keyword.reminder.open");
    cursor.consume("(")?;
    let reminder = match keyword {
        KeywordAtomNode::Parameterless(keyword) => {
            recognize_parameterless_reminder(cursor, *keyword, context)?
        }
        KeywordAtomNode::Ward { cost } => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a Ward reminder attached to its local keyword atom",
            )?;
            recognize_ward_reminder(cursor, cost)?
        }
        KeywordAtomNode::Protection { qualities } => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a Protection reminder attached to its local keyword atom",
            )?;
            recognize_protection_reminder(cursor, qualities)?
        }
        KeywordAtomNode::Landwalk(node) => {
            recognize_qualified_landwalk_reminder(cursor, node, context)?;
            KeywordReminderNode::Parameterless
        }
        KeywordAtomNode::ManaCost(_) | KeywordAtomNode::Quoted(_) => {
            return Err(cursor.fail("a keyword atom that carries reminder text"));
        }
    };
    cursor.enter("keyword.reminder.close");
    cursor.consume(")")?;
    Ok(Some(reminder))
}

/// A reminder after an effect that grants KEYWORDS (or creates tokens with
/// them) explains one of those keywords about the granted objects. Every
/// candidate reads the same tokens; the parenthetical is never skipped.
pub(super) fn recognize_granted_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[GrantedKeyword],
    plural: bool,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.granted");
    if cursor.peek() != Some("(") || keywords.is_empty() {
        return Err(cursor.fail("a reminder of a keyword this effect grants"));
    }
    let checkpoint = cursor.checkpoint();
    let mut best_failure: Option<MachineFailure> = None;
    for (index, keyword) in keywords.iter().enumerate() {
        if index > 0 {
            cursor.rollback(checkpoint);
        }
        match recognize_optional_keyword_reminder_in_context(
            cursor,
            &KeywordAtomNode::Parameterless(*keyword),
            KeywordReminderSubjectContext::GrantedObjects {
                plural,
                keyword: *keyword,
            },
        ) {
            Ok(Some(_)) => return Ok(()),
            Ok(None) => unreachable!("annotation opener was checked"),
            Err(failure) => {
                if best_failure
                    .as_ref()
                    .is_none_or(|best| failure.token_index > best.token_index)
                {
                    best_failure = Some(failure);
                }
            }
        }
    }
    Err(best_failure.expect("at least one granted keyword was tried"))
}

/// A trailing annotation must describe one keyword granted by this parent.
/// Every candidate reuses the same immutable tokens and typed subject binding;
/// an unknown or altered predicate is a committed failure after `(`.
pub(super) fn recognize_collection_keyword_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[GrantedKeyword],
    objects: &ObjectPredicate,
) -> MachineResult<()> {
    recognize_collection_keyword_atom_annotation(
        cursor,
        &keywords
            .iter()
            .copied()
            .map(KeywordAtomNode::Parameterless)
            .collect::<Vec<_>>(),
        objects,
    )
}

pub(super) fn recognize_collection_keyword_atom_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[KeywordAtomNode],
    objects: &ObjectPredicate,
) -> MachineResult<()> {
    if cursor.peek() != Some("(") {
        return Ok(());
    }
    let checkpoint = cursor.checkpoint();
    let mut best_failure = None;
    for (index, keyword) in keywords.iter().enumerate() {
        if index > 0 {
            cursor.rollback(checkpoint);
        }
        match recognize_optional_keyword_reminder_in_context(
            cursor,
            keyword,
            KeywordReminderSubjectContext::BoundCollection(objects),
        ) {
            Ok(Some(_)) => return Ok(()),
            Ok(None) => unreachable!("annotation opener was checked"),
            Err(failure) => {
                if best_failure
                    .as_ref()
                    .is_none_or(|best: &super::super::super::MachineFailure| {
                        failure.token_index > best.token_index
                    })
                {
                    best_failure = Some(failure);
                }
            }
        }
    }
    Err(best_failure.unwrap_or_else(|| cursor.fail("a granted keyword for the annotation")))
}
