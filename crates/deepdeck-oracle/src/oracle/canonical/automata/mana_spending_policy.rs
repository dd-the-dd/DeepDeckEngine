//! The riders on a single typed mana-production result: one reader with
//! typed slots, each sentence naming `this mana`.
//!
//! ```text
//! Riders    := Rider {"." Rider}
//! Rider     := Policy | Retention | Spent
//! Policy    := "Spend this mana only" USE {("or" | ", or") ["to"] USE}
//!            | "This mana" ("can't" | "cannot") "be spent to cast" SPELLS
//! USE       := "to cast" [a|an] SPELLS [ORIGIN]
//! ORIGIN    := "from" ("your" (hand | graveyard | library) | "exile")
//!                                                     (CR 601.2a)
//!            | "to activate" ("abilities" | "an ability") ["of" [a|an] SOURCES]
//! Retention := "Until end of" ("turn" | "combat") "," "you" ("don't" | "do
//!              not") "lose this mana as steps and phases end"
//!                                                     (CR 106.4, 500.4)
//! Spent     := "If" ["any" "of"] "that mana is spent on" [a|an] SPELLS ","
//!              ( "that spell" ("can't" | "cannot") "be countered"
//!                                                     (CR 106.6, 701.6)
//!              | "it gains" KEYWORDS "until end of turn" )
//!                                                     (CR 106.6, 611.2a)
//! SpentTrigger := "When that mana is spent to cast" [a|an] SPELLS "," PROGRAM
//!                                                     (CR 106.6, 603.1)
//! ```
//!
//! Each slot is read at most once; the retention is a per-unit attribute
//! of the produced mana, independent of any spending restriction.
//!
//! The uses form a union (CR 106.6): the mana may be spent on any of them.
//! Each use reads its object with the shared object query; `TYPE source(s)`
//! names the objects of that type as ability sources. At most one cast use
//! and one ability use form a union.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// One permitted use of restricted mana (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaSpendUse {
    /// `cast SPELLS`.
    CastSpell(ObjectPredicate),
    /// `activate abilities [of SOURCES]`: `None` is any ability's source.
    ActivateAbility { source: Option<ObjectPredicate> },
}

/// The typed riders of one mana result. At least one slot is filled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ManaSpendingPolicyNode {
    /// The permitted or barred uses of the mana (CR 106.6).
    pub restriction: Option<ManaSpendRestrictionNode>,
    /// `Until end of turn, you don't lose this mana as steps and phases
    /// end` (CR 106.4): the produced units survive step ends this turn.
    /// `Until end of combat` (firebending, CR 702.189a): they survive the
    /// step ends of the combat phase only.
    pub retained_until_end_of_turn: bool,
    pub retained_until_end_of_combat: bool,
    /// `If that mana is spent on SPELLS, that spell can't be countered`
    /// (CR 106.6): the mana may pay for anything; a matching spell it pays
    /// for can't be countered (CR 701.6).
    pub spent_on_spell_cant_be_countered: Option<ObjectPredicate>,
    /// `If [any of] that mana is spent on SPELLS, it gains KEYWORDS until
    /// end of turn` (CR 106.6, 611.2a): a matching spell the mana pays for
    /// gains the keywords (canonical names) until end of turn, and keeps
    /// them as the permanent it becomes.
    pub spent_on_spell_gains_keywords: Option<(ObjectPredicate, Vec<&'static str>)>,
    /// `When that mana is spent to cast SPELLS, PROGRAM.` (CR 106.6, 603.1):
    /// the ability that triggers when the mana pays for a matching spell,
    /// with its lowered instructions.
    pub spent_on_spell_trigger: Option<(ObjectPredicate, Vec<serde_json::Value>)>,
}

impl ManaSpendingPolicyNode {
    /// The policy of a production without riders.
    fn unrestricted() -> Self {
        Self {
            restriction: None,
            retained_until_end_of_turn: false,
            retained_until_end_of_combat: false,
            spent_on_spell_cant_be_countered: None,
            spent_on_spell_gains_keywords: None,
            spent_on_spell_trigger: None,
        }
    }

    fn is_unrestricted(&self) -> bool {
        *self == Self::unrestricted()
    }
}

impl ManaSpendingPolicyNode {
    /// Whether a retention rider was read (either duration).
    fn retains(&self) -> bool {
        self.retained_until_end_of_turn || self.retained_until_end_of_combat
    }
}

impl ManaSpendingPolicyNode {
    /// Whether the restriction also permits abilities of the cast objects.
    pub(in crate::oracle::canonical) fn also_activates_abilities(&self) -> bool {
        self.restriction
            .as_ref()
            .is_some_and(ManaSpendRestrictionNode::also_activates_abilities)
    }
}

/// The spending restriction slot of the riders (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ManaSpendRestrictionNode {
    /// The spells of the cast use; `None` when only abilities are a use.
    pub spells: Option<ObjectPredicate>,
    /// Every permitted use, in Oracle order; the cast use included.
    pub uses: Vec<ManaSpendUse>,
    pub spell_cant_be_countered: bool,
    /// `This mana can't be spent to cast SPELLS` (CR 106.6): the spells are
    /// the uses the mana is barred from, not the only permitted ones.
    pub prohibited: bool,
}

/// The shape of a permitted union as the runtime restricts it (CR 106.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaSpendUnion<'a> {
    /// Only cast spells matching the predicate.
    CastSpell(&'a ObjectPredicate),
    /// Cast spells, or activate abilities of the same objects.
    CastSpellOrAbilityOfSameObjects(&'a ObjectPredicate),
    /// Any other union of at most one cast use and one ability use; an
    /// ability use without a source admits any ability.
    Uses {
        spells: Option<&'a ObjectPredicate>,
        abilities: Option<Option<&'a ObjectPredicate>>,
    },
}

impl ManaSpendRestrictionNode {
    /// Whether an ability use is part of the union.
    pub(in crate::oracle::canonical) fn also_activates_abilities(&self) -> bool {
        self.uses
            .iter()
            .any(|spend_use| matches!(spend_use, ManaSpendUse::ActivateAbility { .. }))
    }

    /// The ability use's source, `Some(None)` for any ability.
    fn ability_source(&self) -> Option<Option<&ObjectPredicate>> {
        self.uses.iter().find_map(|spend_use| match spend_use {
            ManaSpendUse::ActivateAbility { source } => Some(source.as_ref()),
            ManaSpendUse::CastSpell(_) => None,
        })
    }

    /// The runtime shape of a permitted union. The historical shapes keep
    /// their kinds; the union of other objects is the general one.
    pub(in crate::oracle::canonical) fn union(&self) -> ManaSpendUnion<'_> {
        match (self.spells.as_ref(), self.ability_source()) {
            (Some(spells), None) => ManaSpendUnion::CastSpell(spells),
            (Some(spells), Some(Some(source))) if same_objects_as_abilities(spells, source) => {
                ManaSpendUnion::CastSpellOrAbilityOfSameObjects(spells)
            }
            (spells, abilities) => ManaSpendUnion::Uses { spells, abilities },
        }
    }
}

/// Whether the ability use's sources are the same objects as the cast use's
/// spells (`cast artifact spells or activate abilities of artifacts`).
fn same_objects_as_abilities(spells: &ObjectPredicate, source: &ObjectPredicate) -> bool {
    let spell_filter = crate::oracle::canonical::effects::lower_spell_object_predicate(spells);
    let source_filter = crate::oracle::canonical::effects::lower_permanent_object_predicate(source);
    !source_filter.is_null() && spell_filter.as_ref() == Some(&source_filter)
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_optional_article(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&article)?;
    }
    Ok(())
}

/// The spells of a cast use, read by the shared object query.
fn recognize_spell_query(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectPredicate> {
    consume_optional_article(cursor)?;
    cursor.enter("mana.policy.spell-query");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none()
            && query.predicate.is_in_domain(ObjectKind::Spell)
            && !object_predicate_uses_x(&query.predicate),
        "a spell-domain spending predicate without external numeric bindings",
    )?;
    cursor.enter("mana.policy.predicate-capability");
    cursor.require(
        crate::oracle::canonical::effects::domain_filter_is_representable(&query.predicate),
        "a spell predicate preserving Boolean domain identities",
    )?;
    Ok(query.predicate)
}

/// The spells of a permitted cast use, with an optional origin read by the
/// shared cast-origin child (`a spell from your graveyard`). The origin is
/// one conjunct of the spell predicate; a negated origin (`from anywhere
/// other than`) has no zone the produced mana can name, and is refused.
fn recognize_cast_use_spells(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectPredicate> {
    let spells = recognize_spell_query(cursor)?;
    if !word_at(cursor, 0, "from") {
        return Ok(spells);
    }
    let origin = super::recognize_cast_origin(cursor)?;
    let predicate = ObjectPredicate::Intersection(vec![spells, origin]);
    cursor.enter("mana.policy.cast-origin");
    cursor.require(
        spell_cast_origin(&predicate).is_some_and(|(_, negated)| !negated),
        "one positive zone a spell is cast from",
    )?;
    Ok(predicate)
}

/// The single cast origin of a spell predicate and whether it is negated.
fn spell_cast_origin(predicate: &ObjectPredicate) -> Option<(CastOrigin, bool)> {
    crate::oracle::canonical::effects::split_cast_origin(predicate).and_then(|(_, origin)| origin)
}

/// `activate abilities [of SOURCES]` / `activate an ability [of a SOURCE]`.
fn recognize_activate_use(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ManaSpendUse> {
    cursor.enter("mana.policy.activate-use");
    cursor.consume("activate")?;
    if word_at(cursor, 0, "abilities") {
        cursor.consume("abilities")?;
    } else {
        cursor.consume_phrase(&["an", "ability"])?;
    }
    if !word_at(cursor, 0, "of") {
        return Ok(ManaSpendUse::ActivateAbility { source: None });
    }
    cursor.enter("mana.policy.ability-source");
    cursor.consume("of")?;
    consume_optional_article(cursor)?;
    let mut query = recognize_object_query(cursor)?;
    // `land sources`, `an Assassin source`: the type names the objects
    // whose abilities are a use; `source` adds no further restriction.
    if word_at(cursor, 0, "source") || word_at(cursor, 0, "sources") {
        cursor.enter("mana.policy.ability-source.noun");
        let noun = cursor.peek().unwrap_or_default().to_owned();
        let plural = noun.eq_ignore_ascii_case("sources");
        cursor.consume(&noun)?;
        // `a creature source of the chosen type`: the shared postnominal
        // list of the source continues after its noun.
        cursor.enter("mana.policy.ability-source.postnominal");
        query.predicate = super::continue_unrelated_predicate(
            cursor,
            super::ObjectQueryContext::ORDINARY,
            query.predicate,
            plural,
        )?;
    }
    cursor.enter("mana.policy.ability-source.predicate");
    cursor.require(
        query.controller.is_none()
            && !query.exclude_source
            && !object_predicate_uses_x(&query.predicate)
            && crate::oracle::canonical::effects::domain_filter_is_representable(&query.predicate),
        "an ability-source predicate without a controller or numeric binding",
    )?;
    Ok(ManaSpendUse::ActivateAbility {
        source: Some(query.predicate),
    })
}

/// The width of a connector before a further use: `or` / `, or`, with an
/// optional repeated `to`.
fn further_use_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let mut offset = 0;
    if cursor.peek_ahead(offset) == Some(",") {
        offset += 1;
    }
    if !word_at(cursor, offset, "or") {
        return None;
    }
    offset += 1;
    if word_at(cursor, offset, "to") {
        offset += 1;
    }
    (word_at(cursor, offset, "cast") || word_at(cursor, offset, "activate")).then_some(offset)
}

/// CR 106.6: the runtime spends restricted mana on at most one cast use
/// and one ability use; another union fails here. A source predicate must
/// lower to an object filter.
fn validate_runtime_union(
    cursor: &OracleTokenCursor<'_>,
    uses: &[ManaSpendUse],
) -> MachineResult<Option<ObjectPredicate>> {
    let mut spells = None;
    let mut sources = Vec::new();
    for spend_use in uses {
        match spend_use {
            ManaSpendUse::CastSpell(predicate) => {
                cursor.require(spells.is_none(), "one cast use in a spending union")?;
                spells = Some(predicate.clone());
            }
            ManaSpendUse::ActivateAbility { source } => sources.push(source.clone()),
        }
    }
    cursor.require(sources.len() <= 1, "one ability use in a spending union")?;
    if let Some(Some(source)) = sources.first() {
        cursor.require(
            !crate::oracle::canonical::effects::lower_permanent_object_predicate(source).is_null(),
            "ability sources the shared object filter represents (CR 106.6)",
        )?;
    }
    Ok(spells)
}

/// Whether a spending sentence about the produced mana starts here: `Spend
/// this mana ...` or `This mana can't|cannot be spent ...`.
pub(in crate::oracle::canonical) fn mana_spending_policy_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "spend")
        || (word(0, "this") && word(1, "mana") && (word(2, "can't") || word(2, "cannot")))
}

/// The duration of a retention rider (CR 106.4): the units survive step
/// ends until the turn ends, or until the combat phase ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManaRetentionDuration {
    Turn,
    Combat,
}

/// Whether the retention rider starts here: `Until end of turn|combat, you
/// don't|do not lose this mana`.
fn mana_retention_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "until")
        && word_at(cursor, 1, "end")
        && word_at(cursor, 2, "of")
        && (word_at(cursor, 3, "turn") || word_at(cursor, 3, "combat"))
        && cursor.peek_ahead(4) == Some(",")
        && word_at(cursor, 5, "you")
        && (word_at(cursor, 6, "don't") || (word_at(cursor, 6, "do") && word_at(cursor, 7, "not")))
}

/// `Until end of turn|combat, you don't lose this mana as steps and phases
/// end`.
fn recognize_mana_retention(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaRetentionDuration> {
    cursor.enter("mana.rider.retention.duration");
    cursor.consume_phrase(&["until", "end", "of"])?;
    let duration = if word_at(cursor, 0, "combat") {
        cursor.consume("combat")?;
        ManaRetentionDuration::Combat
    } else {
        cursor.consume("turn")?;
        ManaRetentionDuration::Turn
    };
    cursor.consume_phrase(&[",", "you"])?;
    cursor.enter("mana.rider.retention.verb");
    if word_at(cursor, 0, "do") {
        cursor.consume_phrase(&["do", "not"])?;
    } else {
        cursor.consume("don't")?;
    }
    cursor.consume("lose")?;
    cursor.enter("mana.rider.retention.object");
    cursor.consume_phrase(&["this", "mana"])?;
    cursor.enter("mana.rider.retention.boundary");
    cursor.consume_phrase(&["as", "steps"])?;
    // `as steps end` (firebending, CR 702.189a): inside one combat phase no
    // phase ends before combat does, so the shorter boundary is the same
    // retention only for `until end of combat`.
    if duration == ManaRetentionDuration::Combat && word_at(cursor, 0, "end") {
        cursor.consume("end")?;
        return Ok(duration);
    }
    cursor.consume_phrase(&["and", "phases", "end"])?;
    Ok(duration)
}

/// Whether a retention sentence starts here that keeps `this mana` of an
/// earlier production of the same program (`Whenever this Vehicle attacks,
/// add {W}{W}{W} and you gain 3 life. Until end of turn, you don't lose this
/// mana as steps and phases end.`). Lexical only.
pub(in crate::oracle::canonical) fn mana_retention_amendment_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    mana_retention_starts(cursor)
}

/// The mana productions a program performs itself, in written order: its
/// own `add` actions and those of its optional sentences. A production a
/// performer makes (`that player adds ...`) is that player's mana, never
/// `this mana` of the ability's controller.
fn program_mana_productions<'a>(
    effects: &'a mut [LocalEffectNode],
    productions: &mut Vec<&'a mut AddManaEffectNode>,
) {
    for effect in effects.iter_mut() {
        match effect {
            LocalEffectNode::AddMana(production) => productions.push(production),
            LocalEffectNode::OptionalSequence(sequence) => {
                program_mana_productions(&mut sequence.effects, productions)
            }
            _ => {}
        }
    }
}

/// Reads a retention sentence after the sentence that closed a production
/// (CR 106.4, 500.4): `this mana` is the one production of the program, so
/// the retention is the per-unit attribute of that production, as when the
/// rider directly follows it. No production, several productions, or a
/// production that already retains its mana is an explicit failure.
pub(in crate::oracle::canonical) fn recognize_mana_retention_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut [LocalEffectNode],
) -> MachineResult<()> {
    cursor.enter("mana.rider.retention.antecedent");
    let mut productions = Vec::new();
    program_mana_productions(effects, &mut productions);
    cursor.require(
        productions.len() == 1,
        "exactly one mana production of this program as the antecedent of `this mana`",
    )?;
    let production = productions.pop().expect("one production was proven");
    let duration = recognize_mana_retention(cursor)?;
    cursor.enter("mana.rider.retention.antecedent");
    let mut policy = match &*production {
        AddManaEffectNode::Qualified { policy, .. } => policy.clone(),
        _ => ManaSpendingPolicyNode::unrestricted(),
    };
    cursor.require(
        !policy.retains(),
        "one retention rider for the produced mana",
    )?;
    match duration {
        ManaRetentionDuration::Turn => policy.retained_until_end_of_turn = true,
        ManaRetentionDuration::Combat => policy.retained_until_end_of_combat = true,
    }
    let base = match &*production {
        AddManaEffectNode::Qualified { production, .. } => (**production).clone(),
        other => other.clone(),
    };
    *production = AddManaEffectNode::Qualified {
        production: Box::new(base),
        policy,
    };
    Ok(())
}

/// Whether a rider sentence about the produced mana starts here.
pub(in crate::oracle::canonical) fn mana_result_rider_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    mana_spending_policy_starts(cursor)
        || mana_retention_starts(cursor)
        || spent_mana_rider_starts(cursor)
        || spent_mana_trigger_starts(cursor)
}

/// Whether a whole `When that mana is spent to cast SPELLS, PROGRAM` rider
/// starts here; one whose program or spells are not read keeps its own
/// diagnostics.
fn spent_mana_trigger_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["when", "that", "mana", "is", "spent", "to", "cast"]
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(cursor, offset, word))
        && recognize_spent_mana_trigger(&mut cursor.clone()).is_ok()
}

/// `When that mana is spent to cast SPELLS, PROGRAM` (CR 106.6, 603.1): a
/// triggered ability of the producer. Its program declares no target, since
/// no parent of a mana result declares one.
fn recognize_spent_mana_trigger(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ObjectPredicate, Vec<serde_json::Value>)> {
    cursor.enter("mana.rider.spent-to-cast");
    cursor.consume_phrase(&["when", "that", "mana", "is", "spent", "to", "cast"])?;
    let spells = recognize_spell_query(cursor)?;
    cursor.enter("mana.rider.spent-to-cast.program");
    cursor.consume(",")?;
    let mut terminator = cursor.clone();
    let names = cursor.source_names().to_vec();
    let context = super::triggered_body_context(
        EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf),
        None,
    );
    let program = super::recognize_effect_program_with_context(cursor, &names, None, &context)?;
    let lowered = crate::oracle::canonical::effects::lower_effect_program(cursor, &program)?;
    cursor.enter("mana.rider.spent-to-cast.targets");
    cursor.require(
        lowered.decisions.is_empty(),
        "a spent-mana trigger that declares no target or choice",
    )?;
    // The program read the sentence's end; the parent of the production
    // owns it, unless a reminder of the last action follows it.
    let end = cursor.position().saturating_sub(1);
    if cursor
        .token_slice(end, end + 1)
        .first()
        .is_some_and(|token| token.raw == ".")
    {
        terminator.advance_to(end)?;
        *cursor = terminator;
    }
    Ok((spells, lowered.effects))
}

/// The consequence of a spent-mana rider for the spell it pays for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SpentManaConsequence {
    /// `that spell can't be countered` (CR 701.6).
    CantBeCountered,
    /// `it gains KEYWORDS until end of turn` (CR 611.2a): canonical names.
    GainsKeywords(Vec<&'static str>),
}

/// Whether a whole `If [any of] that mana is spent on SPELLS, CONSEQUENCE`
/// rider starts here. Other spent-mana riders (`it gains riot`, `that
/// creature enters with ...`) are not claimed, so they keep their own
/// diagnostics.
fn spent_mana_rider_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let partitive = word_at(cursor, 1, "any") && word_at(cursor, 2, "of");
    let offset = if partitive { 2 } else { 0 };
    let opens = word_at(cursor, 0, "if")
        && ["that", "mana", "is", "spent", "on"]
            .iter()
            .enumerate()
            .all(|(index, word)| word_at(cursor, offset + 1 + index, word));
    opens && recognize_spent_mana_rider(&mut cursor.clone()).is_ok()
}

/// `If [any of] that mana is spent on SPELLS, that spell can't be countered`
/// or `..., it gains KEYWORDS until end of turn`: the spells the produced
/// mana affects when it pays for them (`any of` names one unit of a
/// multi-unit production, CR 106.6), and what happens to them.
fn recognize_spent_mana_rider(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ObjectPredicate, SpentManaConsequence)> {
    cursor.enter("mana.rider.spent-on");
    cursor.consume("if")?;
    if word_at(cursor, 0, "any") {
        cursor.consume_phrase(&["any", "of"])?;
    }
    cursor.consume_phrase(&["that", "mana", "is", "spent", "on"])?;
    let spells = recognize_spell_query(cursor)?;
    cursor.enter("mana.rider.spent-on.consequence");
    cursor.consume(",")?;
    if word_at(cursor, 0, "it") {
        cursor.enter("mana.rider.spent-on.gains");
        cursor.consume_phrase(&["it", "gains"])?;
        let keywords = recognize_keyword_list(cursor)?
            .into_iter()
            .map(GrantedKeyword::canonical_name)
            .collect::<Vec<_>>();
        cursor.enter("mana.rider.spent-on.gains.duration");
        cursor.consume_phrase(&["until", "end", "of", "turn"])?;
        return Ok((spells, SpentManaConsequence::GainsKeywords(keywords)));
    }
    cursor.consume_phrase(&["that", "spell"])?;
    if word_at(cursor, 0, "cannot") {
        cursor.consume("cannot")?;
    } else {
        cursor.consume("can't")?;
    }
    cursor.consume_phrase(&["be", "countered"])?;
    Ok((spells, SpentManaConsequence::CantBeCountered))
}

/// The riders following a production: each rider sentence after the
/// production's `.`, each slot at most once. The final terminator stays
/// with the parent. A production without riders is returned unchanged.
pub(in crate::oracle::canonical) fn recognize_mana_result_riders(
    cursor: &mut OracleTokenCursor<'_>,
    production: AddManaEffectNode,
) -> MachineResult<AddManaEffectNode> {
    Ok(match recognize_mana_rider_policy(cursor)? {
        Some(policy) => AddManaEffectNode::Qualified {
            production: Box::new(production),
            policy,
        },
        None => production,
    })
}

/// The riders of one mana result, `None` when no rider sentence follows.
pub(in crate::oracle::canonical) fn recognize_mana_rider_policy(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ManaSpendingPolicyNode>> {
    let mut policy = ManaSpendingPolicyNode::unrestricted();
    loop {
        let mut trial = cursor.clone();
        if trial.peek() == Some(".") {
            trial.consume(".")?;
        }
        if !mana_result_rider_starts(&trial) {
            break;
        }
        if spent_mana_trigger_starts(&trial) {
            trial.enter("mana.rider.spent-to-cast");
            trial.require(
                policy.spent_on_spell_trigger.is_none(),
                "one spent-mana trigger for the produced mana",
            )?;
            policy.spent_on_spell_trigger = Some(recognize_spent_mana_trigger(&mut trial)?);
        } else if spent_mana_rider_starts(&trial) {
            trial.enter("mana.rider.spent");
            trial.require(
                policy.spent_on_spell_cant_be_countered.is_none()
                    && policy.spent_on_spell_gains_keywords.is_none(),
                "one spent-mana rider for the produced mana",
            )?;
            match recognize_spent_mana_rider(&mut trial)? {
                (spells, SpentManaConsequence::CantBeCountered) => {
                    policy.spent_on_spell_cant_be_countered = Some(spells);
                }
                (spells, SpentManaConsequence::GainsKeywords(keywords)) => {
                    policy.spent_on_spell_gains_keywords = Some((spells, keywords));
                }
            }
        } else if mana_retention_starts(&trial) {
            trial.enter("mana.rider.retention");
            trial.require(
                !policy.retains(),
                "one retention rider for the produced mana",
            )?;
            match recognize_mana_retention(&mut trial)? {
                ManaRetentionDuration::Turn => policy.retained_until_end_of_turn = true,
                ManaRetentionDuration::Combat => policy.retained_until_end_of_combat = true,
            }
        } else {
            trial.enter("mana.rider.restriction");
            trial.require(
                policy.restriction.is_none(),
                "one spending restriction for the produced mana",
            )?;
            policy.restriction = Some(recognize_mana_spending_policy(&mut trial)?);
        }
        *cursor = trial;
    }
    Ok((!policy.is_unrestricted()).then_some(policy))
}

pub(in crate::oracle::canonical) fn recognize_mana_spending_policy(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaSpendRestrictionNode> {
    cursor.enter("mana.policy.produced-reference");
    let prohibited = !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("spend"));
    if prohibited {
        cursor.consume_phrase(&["this", "mana"])?;
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("cannot"))
        {
            cursor.consume("cannot")?;
        } else {
            cursor.consume("can't")?;
        }
        cursor.enter("mana.policy.prohibited-use");
        cursor.consume_phrase(&["be", "spent", "to", "cast"])?;
    } else {
        cursor.consume_phrase(&["spend", "this", "mana"])?;
        cursor.enter("mana.policy.use");
        cursor.consume_phrase(&["only", "to"])?;
        cursor.require(
            word_at(cursor, 0, "cast") || word_at(cursor, 0, "activate"),
            "a cast or activation use",
        )?;
    }
    let mut uses = Vec::new();
    if prohibited {
        // The barred use states its spells right after `to cast`.
        uses.push(ManaSpendUse::CastSpell(recognize_spell_query(cursor)?));
    } else {
        loop {
            uses.push(if word_at(cursor, 0, "activate") {
                recognize_activate_use(cursor)?
            } else {
                cursor.enter("mana.policy.cast-use");
                cursor.consume("cast")?;
                ManaSpendUse::CastSpell(recognize_cast_use_spells(cursor)?)
            });
            let Some(width) = further_use_width(cursor) else {
                break;
            };
            cursor.enter("mana.policy.use-connector");
            cursor.advance_to(cursor.position() + width)?;
        }
    }
    cursor.enter("mana.policy.runtime-union");
    let spells = validate_runtime_union(cursor, &uses)?;
    // A cast origin restricts the zone the spell is cast from (CR 601.2a);
    // the runtime reads it only as the single permitted cast use.
    cursor.enter("mana.policy.cast-origin.union");
    cursor.require(
        uses.len() == 1
            || !uses.iter().any(|spend_use| {
                matches!(spend_use, ManaSpendUse::CastSpell(predicate)
                    if spell_cast_origin(predicate).is_some())
            }),
        "a cast origin on the only permitted use",
    )?;
    let spell_cant_be_countered = if !prohibited && cursor.peek() == Some(",") {
        cursor.enter("mana.policy.spent-spell-consequence");
        cursor.consume(",")?;
        cursor.consume_phrase(&["and", "that", "spell"])?;
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("cannot"))
        {
            cursor.consume("cannot")?;
        } else {
            cursor.consume("can't")?;
        }
        cursor.consume_phrase(&["be", "countered"])?;
        true
    } else {
        false
    };
    cursor.enter("mana.policy.complete");
    cursor.require(
        !(spell_cant_be_countered && (uses.len() > 1 || spells.is_none())),
        "an uncounterable consequence of a single cast use",
    )?;
    Ok(ManaSpendRestrictionNode {
        spells,
        uses,
        spell_cant_be_countered,
        prohibited,
    })
}

// ---------------------------------------------------------------------------
// Spending allowances (CR 609.4b) and the X payment restriction (CR 107.3)
//
// ```text
// Allowance := "spend" SPENT "as" "though" "it" "were" AS-THOUGH
//            | "mana" "of" "any" "type" "can" "be" "spent"
// SPENT     := "mana" | TYPE "mana"
// AS-THOUGH := "mana" "of" "any" ("color" | "type") | TYPE "mana"
// TYPE      := COLOR | "colorless"                       (CR 106.1b)
// XRule     := "spend" "only" TYPE "mana" "on" "X"       (CR 107.3)
// ```
//
// An allowance is one typed slot: which mana may be spent and what it may
// be spent as. Its scope (`to cast SPELLS`, an anaphor of the permitted
// casts) belongs to the parent that grants it: a casting permission of a
// resolving effect or a static ability. A scope-less allowance has no
// parent here and is refused by every caller.

/// A type of mana (CR 106.1b): one of the five colors, or colorless.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaTypeNode {
    Color(crate::oracle::characteristic_vocabulary::CardColor),
    Colorless,
}

impl ManaTypeNode {
    /// The mana symbol letter of the type (`B`, `C`).
    pub(in crate::oracle::canonical) fn ir_symbol(self) -> &'static str {
        match self {
            Self::Color(color) => color.ir_symbol(),
            Self::Colorless => "C",
        }
    }

    /// The type a single-type mana symbol (`{B}`, `{C}`) produces.
    pub(in crate::oracle::canonical) fn from_symbol(raw: &str) -> Option<Self> {
        use crate::oracle::characteristic_vocabulary::CardColor;
        let letter = raw.strip_prefix('{')?.strip_suffix('}')?;
        [
            Self::Color(CardColor::White),
            Self::Color(CardColor::Blue),
            Self::Color(CardColor::Black),
            Self::Color(CardColor::Red),
            Self::Color(CardColor::Green),
            Self::Colorless,
        ]
        .into_iter()
        .find(|mana_type| letter.eq_ignore_ascii_case(mana_type.ir_symbol()))
    }
}

/// The mana a spending allowance lets its player spend (CR 609.4b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpentManaNode {
    /// `spend mana`: any mana.
    Any,
    /// `spend white mana`, `spend colorless mana`: mana of that type only.
    OfType(ManaTypeNode),
}

/// What the spent mana may be spent as (CR 609.4b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpendAsThoughNode {
    /// `as though it were mana of any color`: it pays colored symbols; a
    /// colorless symbol {C} still needs colorless mana.
    AnyColor,
    /// `as though it were mana of any type` / `mana of any type can be
    /// spent`: it pays any symbol, {C} included.
    AnyType,
    /// `as though it were red mana`.
    OfType(ManaTypeNode),
}

/// One spending allowance (CR 609.4b): independent `spent` and `as though`
/// slots. The scope is the parent's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ManaSpendAllowanceNode {
    pub spent: SpentManaNode,
    pub as_though: SpendAsThoughNode,
}

impl ManaSpendAllowanceNode {
    /// `mana of any type can be spent`.
    pub(in crate::oracle::canonical) const ANY_TYPE: Self = Self {
        spent: SpentManaNode::Any,
        as_though: SpendAsThoughNode::AnyType,
    };
}

/// A mana type word before `mana`: a color word or `colorless`. Pure
/// lookahead.
fn mana_type_word_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        raw.eq_ignore_ascii_case("colorless")
            || crate::oracle::characteristic_vocabulary::lookup_card_color(raw).is_some()
    }) && word_at(cursor, offset + 1, "mana")
}

/// `TYPE mana`.
pub(in crate::oracle::canonical) fn recognize_typed_mana(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaTypeNode> {
    cursor.enter("mana.spending.type");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a color word or `colorless` before `mana`"))?
        .to_owned();
    let mana_type = if raw.eq_ignore_ascii_case("colorless") {
        ManaTypeNode::Colorless
    } else {
        ManaTypeNode::Color(cursor.require_value(
            crate::oracle::characteristic_vocabulary::lookup_card_color(&raw),
            "a color word or `colorless` before `mana`",
        )?)
    };
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume("mana")?;
    Ok(mana_type)
}

/// Whether an allowance starts here: `spend [TYPE] mana as though` or
/// `mana of any type can be spent`. Pure lookahead.
pub(in crate::oracle::canonical) fn mana_spend_allowance_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let passive = ["mana", "of", "any", "type", "can", "be", "spent"]
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(cursor, offset, word));
    let spent = if word_at(cursor, 1, "mana") {
        Some(2)
    } else if mana_type_word_at(cursor, 1) {
        Some(3)
    } else {
        None
    };
    passive
        || (word_at(cursor, 0, "spend")
            && spent.is_some_and(|offset| {
                word_at(cursor, offset, "as") && word_at(cursor, offset + 1, "though")
            }))
}

/// One allowance (see the module grammar). The scope after it stays with
/// the parent.
pub(in crate::oracle::canonical) fn recognize_mana_spend_allowance(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaSpendAllowanceNode> {
    cursor.enter("mana.spending.allowance");
    if word_at(cursor, 0, "mana") {
        cursor.consume_phrase(&["mana", "of", "any", "type", "can", "be", "spent"])?;
        return Ok(ManaSpendAllowanceNode::ANY_TYPE);
    }
    cursor.consume("spend")?;
    cursor.enter("mana.spending.spent");
    let spent = if word_at(cursor, 0, "mana") {
        cursor.consume("mana")?;
        SpentManaNode::Any
    } else {
        SpentManaNode::OfType(recognize_typed_mana(cursor)?)
    };
    cursor.enter("mana.spending.as-though");
    cursor.consume_phrase(&["as", "though", "it", "were"])?;
    let as_though = if word_at(cursor, 0, "mana") {
        cursor.consume_phrase(&["mana", "of", "any"])?;
        if word_at(cursor, 0, "color") {
            cursor.consume("color")?;
            SpendAsThoughNode::AnyColor
        } else {
            cursor.consume("type")?;
            SpendAsThoughNode::AnyType
        }
    } else {
        SpendAsThoughNode::OfType(recognize_typed_mana(cursor)?)
    };
    cursor.enter("mana.spending.allowance-meaning");
    cursor.require(
        match (spent, as_though) {
            // `spend mana as though it were red mana` restricts nothing a
            // payment can use; it is not an allowance.
            (SpentManaNode::Any, SpendAsThoughNode::OfType(_)) => false,
            (SpentManaNode::OfType(spent), SpendAsThoughNode::OfType(as_though)) => {
                spent != as_though
            }
            _ => true,
        },
        "an allowance that lets some mana pay what it otherwise could not (CR 609.4b)",
    )?;
    Ok(ManaSpendAllowanceNode { spent, as_though })
}

/// Whether the X payment restriction starts here: `spend only TYPE mana on
/// X`. Pure lookahead.
pub(in crate::oracle::canonical) fn x_mana_restriction_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "spend")
        && word_at(cursor, 1, "only")
        && mana_type_word_at(cursor, 2)
        && word_at(cursor, 4, "on")
        && word_at(cursor, 5, "x")
}

/// `spend only TYPE mana on X` (CR 107.3, 601.2g): each unit of the X
/// component of the cost is paid with that type. The sentence terminator
/// stays with the parent; the parent proves that its cost has an X.
pub(in crate::oracle::canonical) fn recognize_x_mana_restriction(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaTypeNode> {
    cursor.enter("mana.x-restriction.head");
    cursor.consume_phrase(&["spend", "only"])?;
    let mana_type = recognize_typed_mana(cursor)?;
    cursor.enter("mana.x-restriction.component");
    cursor.consume_phrase(&["on", "x"])?;
    Ok(mana_type)
}

/// `you can't spend mana to cast this spell`: no part of the spell's cost is
/// paid with mana (CR 601.2g-h, 101.2).
const CAST_MANA_PROHIBITION: [&str; 8] = [
    "you", "can't", "spend", "mana", "to", "cast", "this", "spell",
];

/// Whether the mana prohibition of the spell itself starts here. Pure
/// lookahead.
pub(in crate::oracle::canonical) fn cast_mana_prohibition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    CAST_MANA_PROHIBITION
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(cursor, offset, word))
}

/// The mana prohibition of the spell itself. The sentence terminator stays
/// with the parent.
pub(in crate::oracle::canonical) fn recognize_cast_mana_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<()> {
    cursor.enter("mana.cast-prohibition");
    cursor.consume_phrase(&CAST_MANA_PROHIBITION)
}

#[cfg(test)]
#[path = "mana_spending_policy_tests.rs"]
mod tests;
