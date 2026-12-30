use crate::oracle::ability_catalog::{AbilityGrammarRole, lookup_registry};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, LandwalkWord, lookup_noncreature_subtype, lookup_permanent_card_type,
};
use crate::oracle::model::RecognizedEntity;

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
    /// A sentence about any permanent that has the keyword (`This enchantment
    /// can't be the target of spells or abilities.`): the keyword is not
    /// restricted to creatures, so the subject noun is read from the printed
    /// object rather than fixed to one card type.
    PermanentPredicate {
        predicate: &'static [&'static str],
    },
    /// CR 702.40a: the storm trigger, its optional retarget sentence and the
    /// optional sentence stating that a permanent spell's copies are tokens.
    Storm,
    /// CR 702.85a: the cascade trigger in its printed renderings.
    Cascade,
    /// CR 702.132a: how much of the cost another player can pay.
    Assist,
    /// CR 702.22: attacking bands and who divides combat damage.
    Banding,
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
        GrantedKeyword::Assist => "assist",
        GrantedKeyword::Banding => "banding",
        GrantedKeyword::Cascade => "cascade",
        GrantedKeyword::Changeling => "changeling",
        GrantedKeyword::Cipher => "cipher",
        GrantedKeyword::Convoke => "convoke",
        GrantedKeyword::Deathtouch => "deathtouch",
        GrantedKeyword::Defender => "defender",
        GrantedKeyword::Delve => "delve",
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
        GrantedKeyword::Assist => ParameterlessReminderSchema::Assist,
        GrantedKeyword::Banding => ParameterlessReminderSchema::Banding,
        GrantedKeyword::Cascade => ParameterlessReminderSchema::Cascade,
        GrantedKeyword::Cipher => ParameterlessReminderSchema::Exact(&[
            "Then",
            "you",
            "may",
            "exile",
            "this",
            "spell",
            "card",
            "encoded",
            "on",
            "a",
            "creature",
            "you",
            "control",
            ".",
            "Whenever",
            "that",
            "creature",
            "deals",
            "combat",
            "damage",
            "to",
            "a",
            "player",
            ",",
            "its",
            "controller",
            "may",
            "cast",
            "a",
            "copy",
            "of",
            "the",
            "encoded",
            "card",
            "without",
            "paying",
            "its",
            "mana",
            "cost",
            ".",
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
        // CR 702.66a.
        GrantedKeyword::Delve => ParameterlessReminderSchema::Exact(&[
            "Each",
            "card",
            "you",
            "exile",
            "from",
            "your",
            "graveyard",
            "while",
            "casting",
            "this",
            "spell",
            "pays",
            "for",
            "{1}",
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
        GrantedKeyword::Shroud => ParameterlessReminderSchema::PermanentPredicate {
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
        GrantedKeyword::Hexproof => ParameterlessReminderSchema::PermanentPredicate {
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
        GrantedKeyword::Storm => ParameterlessReminderSchema::Storm,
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
        // The printing that states only the payment sentence.
        GrantedKeyword::Convoke => &[ParameterlessReminderSchema::Exact(&[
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
        ])],
        // Printed after another payment keyword's sentence, which already
        // says `while casting this spell`.
        GrantedKeyword::Delve => &[ParameterlessReminderSchema::Exact(&[
            "Each",
            "card",
            "you",
            "exile",
            "from",
            "your",
            "graveyard",
            "pays",
            "for",
            "{1}",
            ".",
        ])],
        GrantedKeyword::Improvise => &[ParameterlessReminderSchema::Exact(&[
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
            // CR 702.19e: trample on a spell.
            ParameterlessReminderSchema::Exact(&[
                "This",
                "spell",
                "can",
                "deal",
                "excess",
                "damage",
                "to",
                "its",
                "target's",
                "controller",
                ".",
            ]),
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
            reminder_holder_noun(subject),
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

/// CR 702.132a: `Another player can pay up to {5} of this spell's cost.`, the
/// amount being the generic mana of the printed cost; a spell with X in its
/// cost adds `You choose the value of X.`
fn recognize_assist_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    consume_exact_tokens(cursor, &["Another", "player", "can", "pay", "up", "to"])?;
    cursor.enter("keyword.assist.reminder.amount");
    cursor.require(
        cursor
            .peek_token()
            .is_some_and(|token| token.token_type == "manaSymbol"),
        "the generic mana another player can pay",
    )?;
    let variable = cursor
        .peek()
        .is_some_and(|symbol| symbol.eq_ignore_ascii_case("{X}"));
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("keyword.assist.reminder.cost");
    consume_exact_tokens(cursor, &["of", "this", "spell's", "cost", "."])?;
    if variable {
        cursor.enter("keyword.assist.reminder.x");
        consume_exact_tokens(cursor, &["You", "choose", "the", "value", "of", "X", "."])?;
    }
    Ok(())
}

/// CR 702.22c, 702.22h, 702.22j-k: `Any creatures with banding, and up to one
/// without, can attack in a band. Bands are blocked as a group. If any
/// creatures with banding you control are blocking or being blocked by a
/// creature, you divide that creature's combat damage, not its controller,
/// among any of the creatures it's being blocked by or is blocking.` An effect
/// that grants the keyword names `a player` and `that player`. A creature that
/// only blocks or only attacks prints its own side, in both halves alike.
fn recognize_banding_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if cursor.peek() == Some("Any") {
        cursor.enter("keyword.banding.reminder.band");
        consume_exact_tokens(
            cursor,
            &[
                "Any",
                "creatures",
                "with",
                "banding",
                ",",
                "and",
                "up",
                "to",
                "one",
                "without",
                ",",
                "can",
                "attack",
                "in",
                "a",
                "band",
                ".",
                "Bands",
                "are",
                "blocked",
                "as",
                "a",
                "group",
                ".",
            ],
        )?;
    }
    cursor.enter("keyword.banding.reminder.controller");
    consume_exact_tokens(cursor, &["If", "any", "creatures", "with", "banding"])?;
    let addressed = cursor.peek() == Some("you");
    if addressed {
        consume_exact_tokens(cursor, &["you", "control"])?;
    } else {
        consume_exact_tokens(cursor, &["a", "player", "controls"])?;
    }
    cursor.enter("keyword.banding.reminder.combat");
    cursor.consume("are")?;
    let blocks = cursor.peek() == Some("blocking");
    if blocks {
        cursor.consume("blocking")?;
    }
    let blocked = if blocks {
        cursor.peek() == Some("or")
    } else {
        true
    };
    if blocks && blocked {
        cursor.consume("or")?;
    }
    if blocked {
        consume_exact_tokens(cursor, &["being", "blocked", "by"])?;
    }
    consume_exact_tokens(cursor, &["a", "creature", ","])?;
    cursor.enter("keyword.banding.reminder.division");
    if addressed {
        consume_exact_tokens(cursor, &["you", "divide"])?;
    } else {
        consume_exact_tokens(cursor, &["that", "player", "divides"])?;
    }
    consume_exact_tokens(
        cursor,
        &[
            "that",
            "creature's",
            "combat",
            "damage",
            ",",
            "not",
            "its",
            "controller",
            ",",
            "among",
            "any",
            "of",
            "the",
            "creatures",
            "it's",
        ],
    )?;
    // The side a creature with banding blocks is the attacker it divides for.
    if blocks {
        consume_exact_tokens(cursor, &["being", "blocked", "by"])?;
    }
    if blocks && blocked {
        consume_exact_tokens(cursor, &["or", "is"])?;
    }
    if blocked {
        cursor.consume("blocking")?;
    }
    cursor.enter("keyword.banding.reminder.terminator");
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
                recognize_generic_keyword_holder(cursor, Some(ObjectCardType::Creature), keyword)?;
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

/// A noun a keyword reminder uses for the object that has the keyword: a
/// permanent card type (`creature`, `artifact`), a noncreature permanent
/// subtype printed on the face (`Equipment`, `Aura`, CR 205.3) or the generic
/// `permanent`. Reminder text states no rule, so the noun only has to name a
/// permanent kind; the keyword's own sentence is validated word by word.
fn reminder_holder_noun(raw: &str) -> bool {
    lookup_permanent_card_type(raw, AcceptedForms::SingularOnly).is_some()
        || lookup_noncreature_subtype(raw).is_some()
        || raw.eq_ignore_ascii_case("permanent")
}

/// The subject of a keyword's reminder sentence: `This NOUN` (the noun is
/// the card type fixed by a creature-only keyword, or any permanent kind when
/// `subject_type` is `None`), the keyword's generic holder (`A creature with
/// infect`), or a gendered personal pronoun naming the character the text
/// names (CR 201.5). Granted and bound subjects keep their own forms.
fn recognize_schema_subject(
    cursor: &mut OracleTokenCursor<'_>,
    subject_type: Option<ObjectCardType>,
    context: KeywordReminderSubjectContext<'_>,
    keyword: GrantedKeyword,
) -> MachineResult<()> {
    let Some(subject_type) = subject_type else {
        return recognize_permanent_reminder_subject(cursor, context, keyword);
    };
    if matches!(context, KeywordReminderSubjectContext::SelfObject) {
        cursor.enter("keyword.reminder.subject");
        cursor.enter("keyword.reminder.body");
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("a"))
        {
            return recognize_generic_keyword_holder(cursor, Some(subject_type), keyword);
        }
        if cursor.peek().is_some_and(|raw| {
            ["he", "she"]
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word))
        }) {
            return cursor.advance_to(cursor.position() + 1);
        }
    }
    recognize_reminder_subject(cursor, subject_type, context)
}

/// The subject of a reminder sentence that holds for any permanent (shroud,
/// hexproof): the printed noun names the object, the agreeing pronoun names
/// granted objects, and a bound collection is named plurally.
fn recognize_permanent_reminder_subject(
    cursor: &mut OracleTokenCursor<'_>,
    context: KeywordReminderSubjectContext<'_>,
    keyword: GrantedKeyword,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.subject");
    match context {
        KeywordReminderSubjectContext::SelfObject => {
            cursor.enter("keyword.reminder.body");
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("a"))
            {
                return recognize_generic_keyword_holder(cursor, None, keyword);
            }
            cursor.consume("This")?;
            let noun = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a singular reminder subject"))?;
            cursor.require(
                reminder_holder_noun(noun),
                "the registered singular keyword reminder subject",
            )?;
            cursor.advance_to(cursor.position() + 1)
        }
        KeywordReminderSubjectContext::BoundCollection(predicate) => {
            cursor.consume_phrase(&["each", "of", "those"])?;
            let noun = cursor
                .peek()
                .ok_or_else(|| cursor.fail("a plural reminder subject"))?;
            if !noun.eq_ignore_ascii_case("permanents") {
                let card_type = lookup_permanent_card_type(noun, AcceptedForms::SingularOrPlural)
                    .filter(|_| {
                        lookup_permanent_card_type(noun, AcceptedForms::SingularOnly).is_none()
                    })
                    .ok_or_else(|| cursor.fail("the registered plural keyword reminder subject"))?;
                cursor.enter("keyword.reminder.subject.binding");
                cursor.require(
                    collection_implies_type(predicate, card_type),
                    "a reminder subject implied by every object in the bound collection",
                )?;
            }
            cursor.advance_to(cursor.position() + 1)
        }
        KeywordReminderSubjectContext::GrantedObjects { plural, keyword } => {
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("a"))
            {
                return recognize_generic_keyword_holder(cursor, None, keyword);
            }
            cursor.enter("keyword.reminder.subject.pronoun");
            cursor.consume(if plural { "They" } else { "It" })
        }
    }
}

/// CR 702.40a: `When you cast this spell, copy it for each spell cast before
/// it this turn. [You may choose new targets for the copies.] [Copies become
/// tokens.]` The retarget sentence is printed only for a spell that has
/// targets; the token sentence only for a permanent spell (CR 707.10f), in
/// the wordings printed on cards. Every other word is the rule's own.
fn recognize_storm_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.storm.reminder.trigger");
    consume_exact_tokens(
        cursor,
        &[
            "When", "you", "cast", "this", "spell", ",", "copy", "it", "for", "each", "spell",
            "cast", "before", "it", "this", "turn", ".",
        ],
    )?;
    cursor.enter("keyword.storm.reminder.targets");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
    {
        consume_exact_tokens(
            cursor,
            &[
                "You", "may", "choose", "new", "targets", "for", "the", "copies", ".",
            ],
        )?;
    }
    cursor.enter("keyword.storm.reminder.tokens");
    if cursor
        .peek()
        .is_some_and(|raw| matches!(raw.to_ascii_lowercase().as_str(), "copies" | "the"))
    {
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        {
            cursor.consume("the")?;
        }
        cursor.consume("copies")?;
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("enter"))
        {
            consume_exact_tokens(cursor, &["enter", "as"])?;
        } else {
            cursor.consume("become")?;
        }
        consume_exact_tokens(cursor, &["tokens", "."])?;
    }
    Ok(())
}

/// CR 702.85a: `When you cast this spell, exile cards from the top of your
/// library until you exile a nonland card that costs less | with lesser mana
/// value. You may cast it without paying its mana cost. Put the exiled cards
/// on the bottom [of your library] in a random order.`
fn recognize_cascade_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("keyword.cascade.reminder.exile");
    consume_exact_tokens(
        cursor,
        &[
            "When", "you", "cast", "this", "spell", ",", "exile", "cards", "from", "the", "top",
            "of", "your", "library", "until", "you", "exile", "a", "nonland", "card",
        ],
    )?;
    cursor.enter("keyword.cascade.reminder.condition");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        consume_exact_tokens(cursor, &["that", "costs", "less"])?;
    } else {
        consume_exact_tokens(cursor, &["with", "lesser", "mana", "value"])?;
    }
    cursor.consume(".")?;
    cursor.enter("keyword.cascade.reminder.cast");
    consume_exact_tokens(
        cursor,
        &[
            "You", "may", "cast", "it", "without", "paying", "its", "mana", "cost", ".",
        ],
    )?;
    cursor.enter("keyword.cascade.reminder.bottom");
    consume_exact_tokens(
        cursor,
        &["Put", "the", "exiled", "cards", "on", "the", "bottom"],
    )?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
    {
        consume_exact_tokens(cursor, &["of", "your", "library"])?;
    }
    consume_exact_tokens(cursor, &["in", "a", "random", "order", "."])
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
                return recognize_generic_keyword_holder(cursor, Some(subject_type), keyword);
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
    subject_type: Option<ObjectCardType>,
    keyword: GrantedKeyword,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.subject.holder");
    cursor.consume("A")?;
    let noun = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a singular reminder subject"))?;
    cursor.require(
        match subject_type {
            Some(subject_type) => {
                lookup_permanent_card_type(noun, AcceptedForms::SingularOnly) == Some(subject_type)
            }
            None => reminder_holder_noun(noun),
        },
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
        match recognize_reminder_schema(cursor, schema, context, keyword) {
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
    keyword: GrantedKeyword,
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.body");
    match schema {
        ParameterlessReminderSchema::SubjectPredicate {
            subject_type,
            predicate,
        } => {
            recognize_schema_subject(cursor, Some(subject_type), context, keyword)?;
            cursor.enter("keyword.reminder.body");
            consume_exact_tokens(cursor, predicate)?;
        }
        ParameterlessReminderSchema::PermanentPredicate { predicate } => {
            recognize_schema_subject(cursor, None, context, keyword)?;
            cursor.enter("keyword.reminder.body");
            consume_exact_tokens(cursor, predicate)?;
        }
        ParameterlessReminderSchema::Storm => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_storm_reminder(cursor)?;
        }
        ParameterlessReminderSchema::Cascade => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_cascade_reminder(cursor)?;
        }
        ParameterlessReminderSchema::Assist => {
            cursor.require(
                matches!(context, KeywordReminderSubjectContext::SelfObject),
                "a registered reminder predicate with a bound collection subject",
            )?;
            recognize_assist_reminder(cursor)?;
        }
        // The same text names no holder, whoever has the keyword.
        ParameterlessReminderSchema::Banding => recognize_banding_reminder(cursor)?,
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
        reminder_holder_noun(subject),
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
    let waterbend = printed_cost.waterbends_for(&reminder_cost);
    cursor.require(
        waterbend || printed_cost.same_cost(&reminder_cost),
        "a reminder cost equal to the printed Ward cost",
    )?;
    cursor.enter("keyword.ward.reminder.terminator");
    cursor.consume(".")?;
    if waterbend {
        // CR 701.67a: how the payer's artifacts and creatures help.
        cursor.enter("keyword.ward.reminder.waterbend-help");
        cursor.consume_phrase(&[
            "They",
            "can",
            "tap",
            "their",
            "artifacts",
            "and",
            "creatures",
            "to",
            "help",
            ".",
            "Each",
            "one",
            "pays",
            "for",
            "{1}",
            ".",
        ])?;
    }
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
        reminder_holder_noun(subject),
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
        // A color, or the color quantity of a characteristic quality
        // (`anything multicolored`, CR 105.2): the reminder repeats the
        // printed adjective.
        let word = match quality {
            ProtectionQuality::Color(color) => color.oracle_name(),
            ProtectionQuality::Predicate(super::super::ObjectPredicate::ColorQuantity(
                quantity,
            )) => quantity.oracle_name(),
            _ => {
                return Err(cursor.fail("a color protection quality described by the reminder"));
            }
        };
        cursor.consume(word)?;
    }
    cursor.enter("keyword.protection.reminder.terminator");
    cursor.consume(".")?;
    Ok(KeywordReminderNode::Protection)
}

/// Consumes no tokens when an atom has no reminder. Once `(` is seen, this
/// child commits and validates the registered reminder schema for that exact
/// keyword atom. Parentheses are therefore never discarded as arbitrary text.
///
/// `preceding` are the atoms of the same keyword list read before this one. A
/// printed reminder after the last atom may explain the whole list; it is read
/// as the registered reminders of the list's keywords, in list order, in the
/// wordings printed on cards (see [`recognize_group_keyword_reminder`]). The
/// atom's own reminder is tried first, so single-keyword behavior and its
/// diagnostics are unchanged.
pub(super) fn recognize_optional_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: &KeywordAtomNode,
    preceding: &[KeywordAtomNode],
) -> MachineResult<Option<KeywordReminderNode>> {
    if preceding.is_empty() || cursor.peek() != Some("(") {
        return recognize_optional_keyword_reminder_in_context(
            cursor,
            keyword,
            KeywordReminderSubjectContext::SelfObject,
        );
    }
    let checkpoint = cursor.checkpoint();
    match recognize_optional_keyword_reminder_in_context(
        cursor,
        keyword,
        KeywordReminderSubjectContext::SelfObject,
    ) {
        Ok(reminder) => Ok(reminder),
        Err(failure) => {
            cursor.rollback(checkpoint);
            let group = preceding
                .iter()
                .chain(std::iter::once(keyword))
                .collect::<Vec<_>>();
            if recognize_group_keyword_reminder(cursor, &group).is_ok() {
                return Ok(Some(KeywordReminderNode::Parameterless));
            }
            cursor.rollback(checkpoint);
            Err(failure)
        }
    }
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
    let reminder = recognize_atom_reminder_body(cursor, keyword, context)?;
    cursor.enter("keyword.reminder.close");
    cursor.consume(")")?;
    Ok(Some(reminder))
}

/// The reminder text of one keyword atom, between the parentheses.
fn recognize_atom_reminder_body(
    cursor: &mut OracleTokenCursor<'_>,
    keyword: &KeywordAtomNode,
    context: KeywordReminderSubjectContext<'_>,
) -> MachineResult<KeywordReminderNode> {
    Ok(match keyword {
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
    })
}

/// A reminder printed once after a keyword list explains the keywords of the
/// list together (CR 207.2c: reminder text is never rules text). It is the
/// registered reminder of each keyword it explains, in list order, in one of
/// the printed joinings:
///
/// ```text
/// GroupReminder := "(" Segment+ ")"
/// Segment       := KEYWORD-REMINDER                       (sentences)
///                | KEYWORD-REMINDER RepeatNote            (a repeated keyword)
///                | "Each instance of KEYWORD triggers separately."
///                | LANDWALK-RUN-REMINDER   (`can't be blocked as long as
///                  defending player controls a Swamp or a Forest.`)
/// ```
///
/// Two adjacent sentences may be printed as one: `This creature P1, and it
/// P2.` and `... , and attacking doesn't ...` are read as the sentences they
/// join. A keyword of the list may be left unexplained (a reminder printed
/// only for the repeated or the least known keyword) but the explained ones
/// keep list order, and no word outside the registered reminders is accepted.
fn recognize_group_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    group: &[&KeywordAtomNode],
) -> MachineResult<()> {
    cursor.enter("keyword.reminder.group");
    let open = cursor.position();
    let mut length = 1;
    while cursor
        .peek_ahead(length)
        .is_some_and(|raw| raw != ")" && raw != "(")
    {
        length += 1;
    }
    cursor.require(
        cursor.peek_ahead(length) == Some(")") && length > 1,
        "a reminder closed by a parenthesis",
    )?;
    let close = open + length;
    let body = normalize_group_reminder_body(cursor.token_slice(open + 1, close));
    let mut distinct: Vec<(&KeywordAtomNode, usize)> = Vec::new();
    for atom in group {
        match distinct.iter().position(|(known, _)| *known == *atom) {
            Some(position) => distinct[position].1 += 1,
            None => distinct.push((*atom, 1)),
        }
    }
    let inner = OracleTokenCursor::new("keyword-reminder-group", &body);
    cursor.require(
        read_group_segments(&inner, &distinct, false),
        "a reminder composed of the registered reminders of the keywords of this list",
    )?;
    cursor.advance_to(close + 1)
}

/// Rewrites the printed joinings of reminder sentences into the sentences
/// they join, so each keyword's registered reminder is read as printed alone.
/// A pronoun `it` naming the subject of the first sentence (`This creature`)
/// stands for that subject, whether the sentences are joined by `, and`, by a
/// comma or by a period; `, and` before another clause ends the sentence.
fn normalize_group_reminder_body(body: &[RecognizedEntity]) -> Vec<RecognizedEntity> {
    let noun = body
        .first()
        .filter(|token| token.raw.eq_ignore_ascii_case("this"))
        .and_then(|_| body.get(1));
    let synthetic = |token: &RecognizedEntity, raw: &str| RecognizedEntity {
        raw: raw.to_string(),
        ..token.clone()
    };
    let is_it = |token: Option<&RecognizedEntity>| {
        token.is_some_and(|token| token.raw.eq_ignore_ascii_case("it"))
    };
    let mut normalized = Vec::with_capacity(body.len() + 2);
    let mut index = 0;
    while index < body.len() {
        let token = &body[index];
        let joined_by_and = token.raw == ","
            && body
                .get(index + 1)
                .is_some_and(|next| next.raw.eq_ignore_ascii_case("and"));
        if joined_by_and {
            normalized.push(synthetic(token, "."));
            match noun {
                Some(noun) if is_it(body.get(index + 2)) => {
                    normalized.push(synthetic(&body[index + 2], "This"));
                    normalized.push(noun.clone());
                    index += 3;
                }
                _ => index += 2,
            }
        } else if token.raw == "," && is_it(body.get(index + 1)) && noun.is_some() {
            let noun = noun.expect("checked above");
            normalized.push(synthetic(token, "."));
            normalized.push(synthetic(&body[index + 1], "This"));
            normalized.push(noun.clone());
            index += 2;
        } else if index > 0 && body[index - 1].raw == "." && is_it(Some(token)) && noun.is_some() {
            normalized.push(synthetic(token, "This"));
            normalized.push(noun.expect("checked above").clone());
            index += 1;
        } else {
            normalized.push(token.clone());
            index += 1;
        }
    }
    normalized
}

/// Reads the remaining reminder text as the reminders of `remaining`
/// keywords, each at most once and in order, ending exactly at the end of the
/// text. At least one keyword must be explained.
fn read_group_segments(
    inner: &OracleTokenCursor<'_>,
    remaining: &[(&KeywordAtomNode, usize)],
    explained_any: bool,
) -> bool {
    if inner.peek().is_none() {
        return explained_any;
    }
    for (index, (atom, count)) in remaining.iter().enumerate() {
        let run = landwalk_run(&remaining[index..]);
        if run >= 2 {
            let mut trial = inner.clone();
            if recognize_landwalk_run_reminder(&mut trial, &remaining[index..index + run]).is_ok()
                && read_group_segments(&trial, &remaining[index + run..], true)
            {
                return true;
            }
        }
        let mut trial = inner.clone();
        if recognize_keyword_segment(&mut trial, atom, *count).is_ok()
            && read_group_segments(&trial, &remaining[index + 1..], true)
        {
            return true;
        }
    }
    false
}

/// The keyword printed as one word of a keyword's own reminder note
/// (`first strike`), from its registry identifier.
fn keyword_words(keyword: GrantedKeyword) -> Option<Vec<&'static str>> {
    Some(keyword_registry_id(keyword)?.split('-').collect())
}

/// The number of consecutive plain landwalk keywords at the head of the
/// list.
fn landwalk_run(remaining: &[(&KeywordAtomNode, usize)]) -> usize {
    remaining
        .iter()
        .take_while(|(atom, count)| {
            *count == 1
                && matches!(
                    atom,
                    KeywordAtomNode::Parameterless(GrantedKeyword::Landwalk(_))
                )
        })
        .count()
}

/// CR 702.14c: several landwalk keywords print one sentence, `This creature
/// can't be blocked as long as defending player controls a Swamp or a
/// Forest.`, naming each land in list order.
fn recognize_landwalk_run_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    run: &[(&KeywordAtomNode, usize)],
) -> MachineResult<()> {
    cursor.enter("keyword.landwalk.reminder.run");
    recognize_reminder_subject(
        cursor,
        ObjectCardType::Creature,
        KeywordReminderSubjectContext::SelfObject,
    )?;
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
    for (index, (atom, _)) in run.iter().enumerate() {
        let KeywordAtomNode::Parameterless(GrantedKeyword::Landwalk(word)) = atom else {
            return Err(cursor.fail("a plain landwalk keyword"));
        };
        if index > 0 {
            cursor.consume("or")?;
        }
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
    }
    cursor.consume(".")
}

/// The printed words that mark one keyword repeated in a list (CR 702.1b:
/// every instance works separately): the registered reminder followed by a
/// note on the repetition, or a reminder that states only the repetition.
fn recognize_keyword_segment(
    cursor: &mut OracleTokenCursor<'_>,
    atom: &KeywordAtomNode,
    count: usize,
) -> MachineResult<()> {
    let repeated = match atom {
        KeywordAtomNode::Parameterless(keyword) if count >= 2 => Some(*keyword),
        _ => None,
    };
    if let Some(keyword) = repeated {
        let words = keyword_words(keyword)
            .ok_or_else(|| cursor.fail("a registered reminder grammar for this keyword"))?;
        // `Each instance of KEYWORD triggers separately.`
        let mut trial = cursor.clone();
        let note = (|| -> MachineResult<()> {
            consume_exact_tokens(&mut trial, &["Each", "instance", "of"])?;
            consume_exact_tokens(&mut trial, &words)?;
            consume_exact_tokens(&mut trial, &["triggers", "separately", "."])
        })();
        if note.is_ok() {
            *cursor = trial;
            return Ok(());
        }
        // The reminder of the keyword worded for two instances (`... until
        // end of turn twice.`).
        if count == 2
            && let Some(wording) = twice_reminder_wording(keyword)
        {
            let mut trial = cursor.clone();
            if consume_exact_tokens(&mut trial, wording).is_ok() {
                *cursor = trial;
                return Ok(());
            }
        }
    }
    recognize_atom_reminder_body(cursor, atom, KeywordReminderSubjectContext::SelfObject)?;
    let Some(keyword) = repeated else {
        return Ok(());
    };
    if count == 2
        && matches!(keyword, GrantedKeyword::Cascade | GrantedKeyword::Myriad)
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("then"))
    {
        return consume_exact_tokens(cursor, &["Then", "do", "it", "again", "."]);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("multiple"))
    {
        let words = keyword_words(keyword)
            .ok_or_else(|| cursor.fail("a registered reminder grammar for this keyword"))?;
        consume_exact_tokens(cursor, &["Multiple", "instances", "of"])?;
        consume_exact_tokens(cursor, &words)?;
        return consume_exact_tokens(cursor, &["each", "trigger", "separately", "."]);
    }
    Ok(())
}

/// The reminder of a keyword whose trigger happens once per instance, worded
/// for exactly two instances in the list.
fn twice_reminder_wording(keyword: GrantedKeyword) -> Option<&'static [&'static str]> {
    match keyword {
        GrantedKeyword::Prowess => Some(&[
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
            "twice",
            ".",
        ]),
        _ => None,
    }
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
