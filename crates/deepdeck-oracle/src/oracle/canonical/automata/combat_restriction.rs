use super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::{
    BooleanConditionNode, EffectDurationNode, GrantedKeyword, ObjectPredicate, ObjectQueryNode,
    PermanentOperandNode, PlayerEffectSubject, QuotedAbilityNode, StaticConditionContext,
    StaticConditionNode, TemporaryKeywordGrantNode, TemporaryKeywordGrantObjectsNode,
    recognize_effect_duration, recognize_object_query, recognize_source_reference,
    recognize_static_condition, recognize_target_list, recognize_trailing_or_supplied_duration,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

pub(in crate::oracle::canonical) enum TemporaryCombatRestrictionParseAttempt {
    Parsed(TemporaryKeywordGrantNode),
    RejectedCandidate(MachineFailure),
    FailedCommitted(MachineFailure),
}

/// Transactionally recognizes a targeted temporary combat restriction. The
/// target grammar is tentative until a combat clause begins. From the
/// clause's action word on, failures belong to this family and remain visible
/// to the parent sequence.
pub(in crate::oracle::canonical) fn try_recognize_temporary_combat_restriction(
    cursor: &mut OracleTokenCursor<'_>,
) -> TemporaryCombatRestrictionParseAttempt {
    let checkpoint = cursor.checkpoint();
    cursor.enter("effect.combat-restriction.targets");
    let targets = match recognize_target_list(cursor) {
        Ok(targets) => targets,
        Err(failure) => {
            cursor.rollback(checkpoint);
            return TemporaryCombatRestrictionParseAttempt::RejectedCandidate(failure);
        }
    };
    cursor.enter("effect.combat-restriction.kind");
    if !combat_clause_starts(cursor) {
        let failure = cursor.fail("a combat restriction or requirement clause");
        cursor.rollback(checkpoint);
        return TemporaryCombatRestrictionParseAttempt::RejectedCandidate(failure);
    }
    match recognize_temporary_combat_clause(cursor, None) {
        Ok(grant) => TemporaryCombatRestrictionParseAttempt::Parsed(TemporaryKeywordGrantNode {
            objects: TemporaryKeywordGrantObjectsNode::Targets(targets),
            keywords: grant.keywords,
            abilities: grant.abilities,
            duration: grant.duration,
        }),
        Err(failure) => TemporaryCombatRestrictionParseAttempt::FailedCommitted(failure),
    }
}

/// Temporary effect frame of the shared combat clause (CR 611.2a):
///
/// ```text
/// Temporary := Clause [Duration]      -- one duration, trailing, inner, or preposed
/// ```
///
/// Each clause becomes the restriction marker of the affected objects for
/// the duration. A pair restriction (`by QUERY`, `except by QUERY`, `can't
/// block QUERY`, `can block only QUERY`) has no per-object marker: each
/// affected object gains the static rule that states it about itself, the
/// rule the static frame lowers (`self` is the object that has the rule).
/// A query naming the ability's source or controller would change meaning
/// inside a rule of another object and fails explicitly, as do the defender
/// restriction (`can't attack you`) and a written block capacity.
pub(in crate::oracle::canonical) fn recognize_temporary_combat_clause(
    cursor: &mut OracleTokenCursor<'_>,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<TemporaryCombatGrant> {
    let mut committed = false;
    let mut clauses = Vec::new();
    let mut inner_duration = None;
    recognize_combat_clause(
        cursor,
        CombatClauseContext::Temporary,
        &mut committed,
        &mut clauses,
        &mut inner_duration,
    )?;
    cursor.enter("effect.combat-restriction.duration");
    let duration = match inner_duration {
        Some(inner) => {
            cursor.require(
                preposed_duration.is_none(),
                "no inner duration after a sentence-level preposed duration",
            )?;
            inner
        }
        None => recognize_trailing_or_supplied_duration(cursor, preposed_duration)?,
    };
    cursor.enter("effect.combat-restriction.marker");
    let mut keywords = Vec::new();
    let mut abilities = Vec::new();
    for clause in &clauses {
        match clause.temporary_marker() {
            Some(keyword) => keywords.push(keyword),
            None => abilities.push(temporary_pair_restriction_rule(cursor, clause)?),
        }
    }
    Ok(TemporaryCombatGrant {
        keywords,
        abilities,
        duration,
    })
}

/// What a temporary combat clause gives each affected object for its
/// duration: restriction markers, and one granted static rule per pair
/// restriction without a per-object marker (CR 611.2a, 113.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TemporaryCombatGrant {
    pub keywords: Vec<GrantedKeyword>,
    pub abilities: Vec<QuotedAbilityNode>,
    pub duration: EffectDurationNode,
}

/// The static rule an affected object gains for a temporary pair
/// restriction. The queried side is evaluated from the object's own rule,
/// so it must not depend on the ability's controller or source.
fn temporary_pair_restriction_rule(
    cursor: &OracleTokenCursor<'_>,
    clause: &CombatClause,
) -> MachineResult<QuotedAbilityNode> {
    if *clause == CombatClause::CantBlockSource {
        // CR 509.1b: the affected object may not block the source of the
        // effect that granted the rule. The granted rule reads that source
        // as `grantingSource`; the runtime fixes it when the rule is granted.
        return Ok(QuotedAbilityNode {
            rule: serde_json::json!({
                "kind": "staticAbility",
                "source": super::super::self_ref(),
                "activeWhile": super::super::active_while_battlefield(),
                "modifiers": [{
                    "kind": "blockRestriction",
                    "attackers": { "kind": "grantingSource" },
                    "blockers": super::super::self_ref(),
                }],
            }),
        });
    }
    let (query, queried_side) = match clause {
        // A count has no queried side: the affected object gains the same
        // minimum-blockers rule on itself.
        CombatClause::MinimumBlockers(_) => {
            let restricted = super::super::self_ref();
            let modifier = super::super::lower_static_combat_clause(cursor, &restricted, clause)?;
            return Ok(QuotedAbilityNode {
                rule: serde_json::json!({
                    "kind": "staticAbility",
                    "source": restricted,
                    "activeWhile": super::super::active_while_battlefield(),
                    "modifiers": [modifier],
                }),
            });
        }
        CombatClause::CantBeBlockedBy(query) | CombatClause::CantBeBlockedExceptBy(query) => {
            (query, "blockers")
        }
        CombatClause::CantBlockObjects(query) | CombatClause::BlockOnly(query) => {
            (query, "attackers")
        }
        _ => {
            return Err(cursor.fail(
                "a temporary combat clause representable as a restriction marker or a granted pair restriction on the affected objects",
            ));
        }
    };
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a temporary pair-restriction query without a controller or source relation",
    )?;
    let restricted = super::super::self_ref();
    let modifier = super::super::lower_static_combat_clause(cursor, &restricted, clause)?;
    cursor.require(
        !value_reads_rule_object(&modifier[queried_side]),
        "a temporary pair-restriction query that does not name the ability's source",
    )?;
    Ok(QuotedAbilityNode {
        rule: serde_json::json!({
            "kind": "staticAbility",
            "source": restricted,
            "activeWhile": super::super::active_while_battlefield(),
            "modifiers": [modifier],
        }),
    })
}

/// Whether a lowered selector reads the rule's own object (`self`, or its
/// controller through it). Oracle text means the ability source there; a
/// granted rule would read the affected object instead.
fn value_reads_rule_object(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            matches!(
                map.get("kind").and_then(serde_json::Value::as_str),
                Some("self" | "abilitySource")
            ) || map.values().any(value_reads_rule_object)
        }
        serde_json::Value::Array(items) => items.iter().any(value_reads_rule_object),
        _ => false,
    }
}

// One combat restriction or requirement placed on the objects of an
/// enclosing subject (CR 508.1c-d attack restrictions and requirements,
/// CR 509.1b-c block restrictions and requirements). The clause carries no
/// subject: the static source frame, the static continuous frame and the
/// temporary effect frame each supply their own. Blocker and attacker
/// qualifications are the shared object query, never a recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CombatClause {
    /// `can't attack`, `can't block`, `can't be blocked`.
    Prohibit(GrantedKeyword),
    /// `can't be blocked by more than one creature`.
    BlockedByAtMostOneCreature,
    /// `can't be blocked by QUERY`: no creature matching QUERY may block it.
    CantBeBlockedBy(ObjectQueryNode),
    /// `can't be blocked except by QUERY`: only creatures matching QUERY may block it.
    CantBeBlockedExceptBy(ObjectQueryNode),
    /// `can't be blocked except by N or more creatures` (CR 509.1b): the
    /// objects may be blocked only if at least N creatures block them. Menace
    /// is the keyword form of N = 2 (CR 702.110b); this clause grants no keyword.
    MinimumBlockers(u32),
    /// `can't block QUERY`: the objects may not block attackers matching QUERY.
    CantBlockObjects(ObjectQueryNode),
    /// `can't block it` / `can't block this creature` in a static ability
    /// whose subject is not its source: the objects may not block the
    /// source (CR 509.1b). The operand is the source self-reference, read
    /// before the object query, never a query matching the source.
    CantBlockSource,
    /// `can block only QUERY`: the objects may block only attackers matching QUERY.
    BlockOnly(ObjectQueryNode),
    /// `can't attack you [or planeswalkers you control]` (CR 508.1c): the
    /// ability controller, and optionally its planeswalkers, are not legal
    /// defenders for the objects.
    CantAttackController { planeswalkers: bool },
    /// `attack(s) each combat if able` / `attack(s) this turn if able`.
    AttacksEachCombat,
    /// `block(s) each combat if able` / `block(s) this turn if able`.
    BlocksEachCombat,
    /// `must be blocked [this turn] if able` (CR 509.1c).
    MustBeBlocked,
    /// `can attack [this turn] as though it didn't have defender` (CR
    /// 702.3b): defender does not restrict the objects' attacks.
    AttackAsThoughNoDefender,
    /// `can't attack alone` (CR 506.5): the object may attack only while
    /// another creature attacks too.
    CantAttackAlone,
    /// `can't block alone` (CR 506.5): the object may block only while
    /// another creature blocks too.
    CantBlockAlone,
    /// `can block an additional N creature(s)` / `can block any number of
    /// creatures` (CR 509.1a): the object may block more than one attacker.
    BlockCapacity(BlockCapacity),
}

/// How many attackers one blocker may block (CR 509.1a): one by default,
/// plus the additional creatures an effect allows, or any number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum BlockCapacity {
    /// `an additional [N] creature(s)`: N more attackers.
    Additional(u32),
    /// `any number of creatures`.
    AnyNumber,
}

impl CombatClause {
    /// The restriction marker a temporary effect places on each affected
    /// object for its duration. Pair restrictions (`by QUERY`, `except by`,
    /// `only`) and defender restrictions have no per-object marker.
    pub(in crate::oracle::canonical) fn temporary_marker(&self) -> Option<GrantedKeyword> {
        Some(match self {
            Self::Prohibit(keyword) => *keyword,
            Self::BlockedByAtMostOneCreature => GrantedKeyword::MaxOneBlocker,
            Self::AttacksEachCombat => GrantedKeyword::AttackEachCombatIfAble,
            Self::BlocksEachCombat => GrantedKeyword::BlockEachCombatIfAble,
            Self::MustBeBlocked => GrantedKeyword::MustBeBlockedIfAble,
            Self::AttackAsThoughNoDefender => GrantedKeyword::AttackAsThoughNoDefender,
            Self::CantAttackAlone => GrantedKeyword::CantAttackAlone,
            Self::CantBlockAlone => GrantedKeyword::CantBlockAlone,
            // A temporary capacity marker states one more attacker or any
            // number; a larger written count has no per-object marker.
            Self::BlockCapacity(BlockCapacity::Additional(1)) => {
                GrantedKeyword::CanBlockAdditionalCreature
            }
            Self::BlockCapacity(BlockCapacity::AnyNumber) => GrantedKeyword::CanBlockAnyNumber,
            Self::BlockCapacity(BlockCapacity::Additional(_))
            | Self::CantBeBlockedBy(_)
            | Self::CantBeBlockedExceptBy(_)
            | Self::MinimumBlockers(_)
            | Self::CantBlockObjects(_)
            | Self::CantBlockSource
            | Self::BlockOnly(_)
            | Self::CantAttackController { .. } => return None,
        })
    }
}

/// Where a combat clause occurs. A static clause states a standing
/// requirement (`each combat`); a temporary clause may instead carry its own
/// duration between the action and `if able` (`attacks this turn if able`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CombatClauseContext {
    Static,
    Temporary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SourceCombatRestrictionNode {
    pub clauses: Vec<CombatClause>,
    /// `as long as CONDITION` (CR 611.3a) gates every clause of the ability.
    pub condition: Option<StaticConditionNode>,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn is_prohibition_word(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("can\u{2019}t")
}

fn as_long_as_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "as") && word_at(cursor, 1, "long") && word_at(cursor, 2, "as")
}

/// The word that introduces a trailing condition of a standing restriction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrailingCondition {
    AsLongAs,
    If,
    Unless,
}

/// `as long as`, `unless`, or `if` not followed by `able` (a requirement's
/// own `if able` belongs to the clause).
fn trailing_condition_introducer(cursor: &OracleTokenCursor<'_>) -> Option<TrailingCondition> {
    if as_long_as_starts(cursor) {
        Some(TrailingCondition::AsLongAs)
    } else if word_at(cursor, 0, "unless") {
        Some(TrailingCondition::Unless)
    } else if word_at(cursor, 0, "if") && !word_at(cursor, 1, "able") {
        Some(TrailingCondition::If)
    } else {
        None
    }
}

/// The width of `this NOUN` naming the ability's source as the blocked
/// attacker of a temporary clause, closed by the clause's duration (`can't
/// block this creature this turn`). A bare `it` is not read here: inside an
/// effect it may name an antecedent instead of the source.
fn temporary_blocked_source_operand_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !word_at(cursor, 0, "this") {
        return None;
    }
    let mut trial = cursor.clone();
    recognize_source_reference(&mut trial, &[], None).ok()?;
    let width = trial.position().checked_sub(cursor.position())?;
    (width > 0 && duration_starts_at(cursor, width)).then_some(width)
}

fn duration_starts_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "until")
        || (word_at(cursor, offset, "this")
            && (word_at(cursor, offset + 1, "turn") || word_at(cursor, offset + 1, "combat")))
}

/// `as though it|they didn't have defender` at `offset`, after an optional
/// temporary duration (`this turn`).
fn defender_exception_follows(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let start = (offset..offset + 4).find(|offset| word_at(cursor, *offset, "as"));
    start.is_some_and(|start| {
        word_at(cursor, start + 1, "though")
            && (word_at(cursor, start + 2, "it") || word_at(cursor, start + 2, "they"))
            && cursor
                .peek_ahead(start + 3)
                .is_some_and(is_negated_past_have_auxiliary)
            && word_at(cursor, start + 4, "have")
            && word_at(cursor, start + 5, "defender")
    })
}

/// `didn't`, with either apostrophe.
fn is_negated_past_have_auxiliary(raw: &str) -> bool {
    raw.replace('\u{2019}', "'").eq_ignore_ascii_case("didn't")
}

/// True when the tokens at the cursor begin a combat clause: the lexical
/// envelope a parent checks before it hands the clause to this child. The
/// clause itself commits only after its combat action word.
pub(in crate::oracle::canonical) fn combat_clause_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let action_follows = |offset: usize| {
        word_at(cursor, offset, "attack")
            || word_at(cursor, offset, "block")
            || (word_at(cursor, offset, "be") && word_at(cursor, offset + 1, "blocked"))
    };
    // `this combat` is a window the marker durations cannot state: the
    // requirement frame (`recognize_combat_requirement`) reads it instead.
    let requirement_follows = |offset: usize| {
        word_at(cursor, offset, "each")
            || (duration_starts_at(cursor, offset)
                && !(word_at(cursor, offset, "this") && word_at(cursor, offset + 1, "combat")))
    };
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some(word) if is_prohibition_word(word) => action_follows(1),
        Some("can") => {
            (word_at(cursor, 1, "block")
                && (word_at(cursor, 2, "only") || block_capacity_follows(cursor, 2)))
                || (word_at(cursor, 1, "attack") && defender_exception_follows(cursor, 2))
        }
        Some("attack" | "attacks" | "block" | "blocks") => requirement_follows(1),
        Some("must") => word_at(cursor, 1, "be") && word_at(cursor, 2, "blocked"),
        _ => false,
    }
}

/// `an additional [N] creature(s)` or `any number of creatures` at `offset`.
fn block_capacity_follows(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    (word_at(cursor, offset, "an") && word_at(cursor, offset + 1, "additional"))
        || (word_at(cursor, offset, "any")
            && word_at(cursor, offset + 1, "number")
            && word_at(cursor, offset + 2, "of"))
}

/// `an additional [N] creature(s)` | `any number of creatures` (CR 509.1a),
/// after `can block`. The count is a written cardinal (`seven`,
/// `ninety-nine`); `creature` agrees with one, `creatures` with more.
fn recognize_block_capacity(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<BlockCapacity> {
    cursor.enter("combat-clause.block-capacity");
    if word_at(cursor, 0, "any") {
        cursor.consume_phrase(&["any", "number", "of", "creatures"])?;
        return Ok(BlockCapacity::AnyNumber);
    }
    cursor.consume_phrase(&["an", "additional"])?;
    cursor.enter("combat-clause.block-capacity.count");
    let count = if word_at(cursor, 0, "creature") {
        1
    } else {
        let raw = cursor
            .peek()
            .ok_or_else(|| cursor.fail("a written count of additional creatures"))?
            .to_owned();
        let count = crate::oracle::canonical::numeric::parse_number_word(&raw)
            .filter(|count| *count > 1)
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| cursor.fail("a written count of two or more additional creatures"))?;
        cursor.consume(&raw)?;
        count
    };
    cursor.enter("combat-clause.block-capacity.noun");
    cursor.consume(if count == 1 { "creature" } else { "creatures" })?;
    Ok(BlockCapacity::Additional(count))
}

/// Static source frame:
///
/// ```text
/// Restriction := ["as long as" Condition ","] Source Clause ("and" Clause)*
///                ["as long as" Condition] "."
/// ```
///
/// `committed` becomes true once a combat restriction word has been read, so
/// that the parent can surface this family's failure instead of a generic one.
pub(in crate::oracle::canonical) fn recognize_source_combat_restriction(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    committed: &mut bool,
) -> MachineResult<SourceCombatRestrictionNode> {
    let mut condition = None;
    if as_long_as_starts(cursor) {
        cursor.enter("static.combat-restriction.leading-condition");
        cursor.consume_phrase(&["as", "long", "as"])?;
        *committed = true;
        condition = Some(recognize_static_condition(
            cursor,
            StaticConditionContext {
                source_subject: false,
                name_links,
                name_failure,
            },
        )?);
        cursor.enter("static.combat-restriction.leading-condition.separator");
        cursor.consume(",")?;
    }
    cursor.enter("static.combat-restriction.source");
    // `As long as this creature is enchanted, it can't block`: the source the
    // leading condition reads is the antecedent of `it`.
    let condition_source = condition
        .as_ref()
        .and_then(super::condition_object_antecedent)
        .and_then(|reference| match reference {
            super::PermanentEffectReference::Source(source) => Some(source),
            _ => None,
        });
    match condition_source {
        Some(source) => {
            super::recognize_source_reference_with_antecedent(
                cursor,
                name_links,
                name_failure,
                Some(&source),
            )?;
        }
        None => {
            recognize_source_reference(cursor, name_links, name_failure)?;
        }
    }
    let mut clauses = Vec::new();
    loop {
        // The source is the clause subject: an anchorless comparative of its
        // arguments (`can't be blocked by creatures with greater power`)
        // compares with it.
        super::with_clause_subject(
            cursor,
            Some(super::PermanentEffectReference::Source(
                super::LocalObjectReference::SourceSelf,
            )),
            |cursor| {
                recognize_combat_clause(
                    cursor,
                    CombatClauseContext::Static,
                    committed,
                    &mut clauses,
                    &mut None,
                )
            },
        )?;
        cursor.enter("static.combat-restriction.connector");
        if word_at(cursor, 0, "and") {
            cursor.consume("and")?;
            continue;
        }
        break;
    }
    if let Some(introducer) = trailing_condition_introducer(cursor) {
        // `as long as C` and `if C` gate the restriction on C; `unless C`
        // gates it on not-C (CR 508.1c, 509.1b: checked as the attack or
        // block is declared, which a continuously evaluated static condition
        // observes). Each is the one shared static condition language.
        cursor.require(
            condition.is_none(),
            "one condition for the combat restriction",
        )?;
        cursor.enter("static.combat-restriction.trailing-condition");
        match introducer {
            TrailingCondition::AsLongAs => cursor.consume_phrase(&["as", "long", "as"])?,
            TrailingCondition::If => cursor.consume("if")?,
            TrailingCondition::Unless => cursor.consume("unless")?,
        }
        *committed = true;
        let read = recognize_static_condition(
            cursor,
            StaticConditionContext {
                source_subject: true,
                name_links,
                name_failure,
            },
        )?;
        condition = Some(match introducer {
            TrailingCondition::AsLongAs | TrailingCondition::If => read,
            TrailingCondition::Unless => BooleanConditionNode::Not(Box::new(read)),
        });
    }
    if cursor.peek() == Some(".") {
        cursor.consume(".")?;
    }
    cursor.enter("static.combat-restriction.complete");
    cursor.finish()?;
    Ok(SourceCombatRestrictionNode { clauses, condition })
}

/// `if able` closes a requirement (CR 508.1d, 509.1c). An attack or block
/// requirement holds `each combat`; `must be blocked` (`bare_if_able`) holds
/// whenever the object attacks. A temporary requirement may name its own
/// duration instead, returned through `duration` for the effect parent.
fn recognize_requirement_tail(
    cursor: &mut OracleTokenCursor<'_>,
    context: CombatClauseContext,
    bare_if_able: bool,
    duration: &mut Option<EffectDurationNode>,
) -> MachineResult<()> {
    cursor.enter("combat-clause.requirement");
    if bare_if_able && word_at(cursor, 0, "if") {
        // `must be blocked if able`: no recurrence word.
    } else if word_at(cursor, 0, "each") {
        cursor.consume_phrase(&["each", "combat"])?;
    } else {
        cursor.require(
            context == CombatClauseContext::Temporary,
            "`each combat if able` for a standing requirement",
        )?;
        cursor.require(
            duration.is_none(),
            "one duration for the temporary requirement",
        )?;
        cursor.enter("combat-clause.requirement.duration");
        *duration = Some(recognize_effect_duration(cursor)?);
    }
    cursor.enter("combat-clause.requirement.if-able");
    cursor.consume_phrase(&["if", "able"])
}

/// A bare `can't block` ends at a connector, a condition, a duration or the
/// sentence end; anything else is the attacker query of `can't block QUERY`.
fn bare_block_prohibition_ends(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_none_or(|raw| raw == "." || raw == ",")
        || word_at(cursor, 0, "and")
        || trailing_condition_introducer(cursor).is_some()
        || duration_starts_at(cursor, 0)
}

/// Shared combat clause child:
///
/// ```text
/// Clause      := ("attack" | "attacks") Requirement
///              | ("block" | "blocks") Requirement
///              | "must be blocked" Requirement
///              | "can block only" Query
///              | "can block" Capacity ("each combat" | Duration)?
///              | "can attack" Duration? "as though" (it|they) "didn't have defender"
///              | "can't" Prohibition
/// Requirement := "each combat if able" | Duration "if able"   (temporary only)
/// Capacity    := "an additional" [Count] ("creature" | "creatures")
///              | "any number of creatures"
/// Prohibition := "attack" ["or" "block"] ["alone"]
///              | "attack you" ["or planeswalkers you control"]
///              | "block" ["alone" | Query]
///              | "be blocked" [Duration] [("by" ("more than one creature" | Blockers))
///                                         | ("except by" Blockers)]
/// Blockers    := Query ("or" "by" Query)*
/// ```
///
/// The inner duration of `be blocked` (`can't be blocked this turn except by
/// Walls`) is read only in a temporary clause and only when a blocker
/// qualification follows it; otherwise the parent reads the trailing one.
///
/// `committed` becomes true after the combat action word.
pub(in crate::oracle::canonical) fn recognize_combat_clause(
    cursor: &mut OracleTokenCursor<'_>,
    context: CombatClauseContext,
    committed: &mut bool,
    clauses: &mut Vec<CombatClause>,
    duration: &mut Option<EffectDurationNode>,
) -> MachineResult<()> {
    cursor.enter("static.combat-restriction.clause");
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some(verb @ ("attack" | "attacks" | "block" | "blocks")) => {
            let attack = verb.starts_with("attack");
            let verb = verb.to_owned();
            cursor.consume(&verb)?;
            *committed = true;
            recognize_requirement_tail(cursor, context, false, duration)?;
            clauses.push(if attack {
                CombatClause::AttacksEachCombat
            } else {
                CombatClause::BlocksEachCombat
            });
            return Ok(());
        }
        Some("must") => {
            cursor.consume("must")?;
            cursor.enter("combat-clause.must-be-blocked");
            cursor.consume_phrase(&["be", "blocked"])?;
            *committed = true;
            recognize_requirement_tail(cursor, context, true, duration)?;
            clauses.push(CombatClause::MustBeBlocked);
            return Ok(());
        }
        Some("can") if word_at(cursor, 1, "attack") => {
            // CR 702.3b: `can attack [DURATION] as though it didn't have
            // defender`; a temporary clause may carry its own duration.
            cursor.consume("can")?;
            cursor.enter("combat-clause.defender-exception");
            cursor.consume("attack")?;
            *committed = true;
            if duration_starts_at(cursor, 0) {
                cursor.require(
                    context == CombatClauseContext::Temporary && duration.is_none(),
                    "one duration for a temporary defender exception",
                )?;
                *duration = Some(recognize_effect_duration(cursor)?);
            }
            cursor.enter("combat-clause.defender-exception.as-though");
            cursor.consume_phrase(&["as", "though"])?;
            let pronoun = cursor
                .peek()
                .filter(|raw| raw.eq_ignore_ascii_case("it") || raw.eq_ignore_ascii_case("they"))
                .map(str::to_owned)
                .ok_or_else(|| cursor.fail("`it` or `they` naming the restricted objects"))?;
            cursor.consume(&pronoun)?;
            let negated = cursor
                .peek()
                .filter(|raw| is_negated_past_have_auxiliary(raw))
                .map(str::to_owned)
                .ok_or_else(|| cursor.fail("`didn't have defender`"))?;
            cursor.consume(&negated)?;
            cursor.consume_phrase(&["have", "defender"])?;
            clauses.push(CombatClause::AttackAsThoughNoDefender);
            return Ok(());
        }
        Some("can") if block_capacity_follows(cursor, 2) => {
            // CR 509.1a: `can block an additional creature each combat`; a
            // temporary capacity may carry its own duration instead.
            cursor.consume("can")?;
            cursor.consume("block")?;
            *committed = true;
            let capacity = recognize_block_capacity(cursor)?;
            cursor.enter("combat-clause.block-capacity.window");
            if word_at(cursor, 0, "each") {
                cursor.consume_phrase(&["each", "combat"])?;
            } else if duration_starts_at(cursor, 0) && !word_at(cursor, 1, "combat") {
                cursor.require(
                    context == CombatClauseContext::Temporary && duration.is_none(),
                    "one duration for a temporary block capacity",
                )?;
                *duration = Some(recognize_effect_duration(cursor)?);
            }
            clauses.push(CombatClause::BlockCapacity(capacity));
            return Ok(());
        }
        Some("can") => {
            cursor.consume("can")?;
            cursor.enter("combat-clause.block-only");
            cursor.consume("block")?;
            *committed = true;
            cursor.consume("only")?;
            cursor.enter("combat-clause.block-only.attackers");
            clauses.push(CombatClause::BlockOnly(recognize_object_query(cursor)?));
            return Ok(());
        }
        _ => {}
    }
    cursor.enter("static.combat-restriction.prohibition");
    let word = cursor
        .peek()
        .filter(|raw| is_prohibition_word(raw))
        .ok_or_else(|| cursor.fail("the prohibition `can't` or `attacks each combat if able`"))?
        .to_owned();
    cursor.consume(&word)?;
    cursor.enter("static.combat-restriction.kind");
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("attack") => {
            cursor.consume("attack")?;
            *committed = true;
            if word_at(cursor, 0, "you") {
                cursor.enter("combat-clause.defender");
                cursor.consume("you")?;
                let planeswalkers = word_at(cursor, 0, "or");
                if planeswalkers {
                    cursor.consume_phrase(&["or", "planeswalkers", "you", "control"])?;
                }
                clauses.push(CombatClause::CantAttackController { planeswalkers });
                return Ok(());
            }
            // `can't attack [or block] alone` (CR 506.5): `alone` closes
            // the coordinated prohibition and qualifies every action of it.
            let alone = word_at(cursor, 0, "alone")
                || (word_at(cursor, 0, "or")
                    && word_at(cursor, 1, "block")
                    && word_at(cursor, 2, "alone"));
            if alone {
                cursor.enter("combat-clause.alone");
                clauses.push(CombatClause::CantAttackAlone);
                if word_at(cursor, 0, "or") {
                    cursor.consume_phrase(&["or", "block"])?;
                    clauses.push(CombatClause::CantBlockAlone);
                }
                cursor.consume("alone")?;
                return Ok(());
            }
            clauses.push(CombatClause::Prohibit(GrantedKeyword::CantAttack));
            if word_at(cursor, 0, "or") && word_at(cursor, 1, "block") {
                cursor.consume_phrase(&["or", "block"])?;
                clauses.push(CombatClause::Prohibit(GrantedKeyword::CantBlock));
            }
        }
        Some("block") => {
            cursor.consume("block")?;
            *committed = true;
            if word_at(cursor, 0, "alone") {
                cursor.enter("combat-clause.alone");
                cursor.consume("alone")?;
                clauses.push(CombatClause::CantBlockAlone);
            } else if word_at(cursor, 0, "or")
                && word_at(cursor, 1, "be")
                && word_at(cursor, 2, "blocked")
                && word_at(cursor, 3, "by")
            {
                // `can't block or be blocked by QUERY` (CR 509.1b): both
                // coordinated actions share the trailing object query. The
                // subject can't block those objects, and those objects can't
                // block it: two independent restrictions over one query.
                cursor.enter("static.combat-restriction.block-or-be-blocked");
                cursor.consume_phrase(&["or", "be", "blocked", "by"])?;
                let query = recognize_blocker_query(cursor)?;
                clauses.push(CombatClause::CantBlockObjects(query.clone()));
                clauses.push(CombatClause::CantBeBlockedBy(query));
            } else if bare_block_prohibition_ends(cursor) {
                clauses.push(CombatClause::Prohibit(GrantedKeyword::CantBlock));
            } else if context == CombatClauseContext::Static
                && super::blocked_source_operand_width(cursor).is_some()
            {
                // `Creatures with power less than this creature's power
                // can't block it`: the source self-reference, read before
                // the object query (selector_atom.rs).
                cursor.enter("static.combat-restriction.blocked-source");
                super::recognize_blocked_source_operand(cursor)?;
                clauses.push(CombatClause::CantBlockSource);
            } else if context == CombatClauseContext::Temporary
                && let Some(width) = temporary_blocked_source_operand_width(cursor)
            {
                // `Target creature can't block this creature this turn`: the
                // source self-reference closed by the effect's duration.
                cursor.enter("effect.combat-restriction.blocked-source");
                cursor.advance_to(cursor.position() + width)?;
                clauses.push(CombatClause::CantBlockSource);
            } else {
                cursor.enter("static.combat-restriction.blocked-attackers");
                clauses.push(CombatClause::CantBlockObjects(recognize_object_query(
                    cursor,
                )?));
            }
        }
        Some("be") => {
            cursor.consume("be")?;
            cursor.enter("static.combat-restriction.passive-action");
            cursor.consume("blocked")?;
            *committed = true;
            if context == CombatClauseContext::Temporary
                && duration.is_none()
                && duration_starts_at(cursor, 0)
            {
                // CR 611.2a: `can't be blocked this turn except by QUERY`.
                let mut trial = cursor.clone();
                if let Ok(inner) = recognize_effect_duration(&mut trial)
                    && (word_at(&trial, 0, "except") || word_at(&trial, 0, "by"))
                {
                    *cursor = trial;
                    *duration = Some(inner);
                }
            }
            cursor.enter("static.combat-restriction.blockers");
            if word_at(cursor, 0, "by") {
                cursor.consume("by")?;
                if word_at(cursor, 0, "more") {
                    cursor.consume_phrase(&["more", "than", "one", "creature"])?;
                    clauses.push(CombatClause::BlockedByAtMostOneCreature);
                } else {
                    clauses.push(CombatClause::CantBeBlockedBy(recognize_blocker_query(
                        cursor,
                    )?));
                }
            } else if word_at(cursor, 0, "except") {
                cursor.consume_phrase(&["except", "by"])?;
                if minimum_blockers_follow(cursor) {
                    clauses.push(CombatClause::MinimumBlockers(recognize_minimum_blockers(
                        cursor,
                    )?));
                } else {
                    clauses.push(CombatClause::CantBeBlockedExceptBy(
                        recognize_blocker_query(cursor)?,
                    ));
                }
            } else {
                clauses.push(CombatClause::Prohibit(GrantedKeyword::CantBeBlocked));
            }
        }
        _ => return Err(cursor.fail("`attack`, `block`, or `be blocked`")),
    }
    Ok(())
}

/// A written count followed by `or more`: the minimum number of blockers,
/// not an object query.
fn minimum_blockers_follow(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .and_then(crate::oracle::canonical::numeric::parse_number_word)
        .is_some()
        && word_at(cursor, 1, "or")
        && word_at(cursor, 2, "more")
}

/// `N "or" "more" "creatures"` after `except by` (CR 509.1b). The count is a
/// written cardinal of two or more; the blockers are any creatures, so a
/// qualified noun (`three or more Walls`) is refused.
fn recognize_minimum_blockers(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<u32> {
    cursor.enter("static.combat-restriction.blockers.minimum");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a written count of blockers"))?
        .to_owned();
    let count = crate::oracle::canonical::numeric::parse_number_word(&raw)
        .filter(|count| *count > 1)
        .and_then(|count| u32::try_from(count).ok())
        .ok_or_else(|| cursor.fail("a written count of two or more blockers"))?;
    cursor.consume(&raw)?;
    cursor.consume_phrase(&["or", "more"])?;
    cursor.enter("static.combat-restriction.blockers.minimum.noun");
    cursor.consume("creatures")?;
    Ok(count)
}

/// `QUERY ("or" "by" QUERY)*`: the blockers a `be blocked` clause names.
/// Coordinated `by` phrases name one union of blockers (`except by Vehicles
/// or by creatures with haste`, CR 509.1b). Each alternative is the shared
/// object query; a controller or source relation of an alternative has no
/// representation in the union and fails.
fn recognize_blocker_query(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectQueryNode> {
    let first = recognize_object_query(cursor)?;
    if !(word_at(cursor, 0, "or") && word_at(cursor, 1, "by")) {
        return Ok(first);
    }
    let mut alternatives = vec![first];
    while word_at(cursor, 0, "or") && word_at(cursor, 1, "by") {
        cursor.enter("static.combat-restriction.blockers.alternative");
        cursor.consume_phrase(&["or", "by"])?;
        alternatives.push(recognize_object_query(cursor)?);
    }
    cursor.require(
        alternatives
            .iter()
            .all(|query| query.controller.is_none() && !query.exclude_source),
        "coordinated blocker queries without a controller or source relation",
    )?;
    Ok(ObjectQueryNode {
        predicate: ObjectPredicate::Union(
            alternatives
                .into_iter()
                .map(|query| query.predicate)
                .collect(),
        ),
        controller: None,
        exclude_source: false,
    })
}

/// The window of an effect-created combat requirement (CR 611.2a): an
/// ordinary effect duration, or the current combat only (`this combat`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CombatRequirementWindow {
    Duration(EffectDurationNode),
    ThisCombat,
}

/// What a requirement asks of its creatures (CR 508.1d, 509.1c). The
/// direction is the player attacked or the attacker blocked, when written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CombatRequirementDirection {
    /// `attack(s) [PLAYER] ... if able`.
    Attack {
        defender: Option<PlayerEffectSubject>,
    },
    /// `block(s) [OBJECT] ... if able`.
    Block {
        attacker: Option<PermanentOperandNode>,
    },
}

/// `SUBJECT attacks|blocks [RECIPIENT] WINDOW if able`: an effect-created
/// requirement over the creatures of its subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CombatRequirementNode {
    pub creatures: PermanentOperandNode,
    pub direction: CombatRequirementDirection,
    pub window: CombatRequirementWindow,
}

impl CombatRequirementNode {
    /// The ordinary duration of the window; `this combat` has none.
    pub(in crate::oracle::canonical) fn duration(&self) -> Option<&EffectDurationNode> {
        match &self.window {
            CombatRequirementWindow::Duration(duration) => Some(duration),
            CombatRequirementWindow::ThisCombat => None,
        }
    }
}

/// The lexical envelope of an effect requirement at the cursor: an `attack`
/// or `block` verb of the requirement frame in either number, whose clause
/// closes with `if able` before the sentence ends. A parent checks it before
/// it hands the predicate to `recognize_combat_requirement`.
pub(in crate::oracle::canonical) fn combat_requirement_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let verb = cursor.peek().is_some_and(|raw| {
        super::lookup_verb(raw, &[super::VerbLemma::Attack, super::VerbLemma::Block]).is_some_and(
            |(entry, _)| {
                entry
                    .frames
                    .contains(&super::ArgumentFrame::CombatRequirement)
            },
        )
    });
    verb && (1..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| !matches!(*raw, "." | ";" | ":" | "("))
        .any(|(offset, raw)| raw.eq_ignore_ascii_case("if") && word_at(cursor, offset + 1, "able"))
}

/// Effect frame of a combat requirement (CR 508.1d, 509.1c):
///
/// ```text
/// Requirement := ("attack" | "attacks") [Player] Window "if able"
///              | ("block" | "blocks") [Object] Window "if able"
/// Window      := "this combat" | Duration
/// ```
///
/// The subject was read by the parent, which states the verb agreement
/// (`creatures ... attack`, `target creature blocks`, the bare verb after a
/// causative `have`). The player is the shared effect-player reference; the
/// blocked object is the shared permanent operand. A standing `each combat`
/// belongs to the static and marker frames and fails here explicitly.
pub(in crate::oracle::canonical) fn recognize_combat_requirement(
    cursor: &mut OracleTokenCursor<'_>,
    creatures: PermanentOperandNode,
    agreement: super::VerbAgreement,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &super::EffectRecognitionContext,
) -> MachineResult<CombatRequirementNode> {
    cursor.enter("effect.combat-requirement.verb");
    let (lemma, _) = super::recognize_operand_verb(
        cursor,
        agreement,
        &[super::VerbLemma::Attack, super::VerbLemma::Block],
        &[super::ArgumentFrame::CombatRequirement],
    )?
    .ok_or_else(|| cursor.fail("`attack` or `block` in the number its subject requires"))?;
    let recipient_written =
        !(word_at(cursor, 0, "if") || word_at(cursor, 0, "each") || duration_starts_at(cursor, 0));
    let direction = if lemma == super::VerbLemma::Attack {
        cursor.enter("effect.combat-requirement.defender");
        let defender = if recipient_written {
            Some(
                super::source_sacrifice::atomic_action::player_subject::recognize_player_effect_subject(
                    cursor,
                    super::PlayerBinding(context.current_effect_index.unwrap_or(usize::MAX)),
                    None,
                    context.frame.event_player,
                )?,
            )
        } else {
            None
        };
        CombatRequirementDirection::Attack { defender }
    } else {
        cursor.enter("effect.combat-requirement.attacker");
        let attacker = if recipient_written {
            let attacker = super::recognize_contextual_permanent_operand(
                cursor,
                name_links,
                name_failure,
                context,
            )?;
            cursor.require(
                !matches!(attacker, PermanentOperandNode::Collection { .. }),
                "one attacker the requirement names, not a collection",
            )?;
            Some(attacker)
        } else {
            None
        };
        CombatRequirementDirection::Block { attacker }
    };
    cursor.enter("effect.combat-requirement.window");
    cursor.require(
        !word_at(cursor, 0, "each"),
        "a temporary window (`this turn`, `this combat`); `each combat` is a standing requirement",
    )?;
    let window = if word_at(cursor, 0, "this") && word_at(cursor, 1, "combat") {
        cursor.require(
            context.preposed_duration.is_none(),
            "one window for the requirement",
        )?;
        cursor.consume_phrase(&["this", "combat"])?;
        CombatRequirementWindow::ThisCombat
    } else {
        let duration =
            recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?;
        cursor.require(
            duration != EffectDurationNode::Indefinite,
            "a window for the requirement (`this turn`, `this combat`, a duration)",
        )?;
        CombatRequirementWindow::Duration(duration)
    };
    cursor.enter("effect.combat-requirement.if-able");
    cursor.consume_phrase(&["if", "able"])?;
    Ok(CombatRequirementNode {
        creatures,
        direction,
        window,
    })
}

/// `All creatures able to block OBJECT [DURATION] do so.` (CR 509.1c): the
/// lure requirement, an effect frame whose object is the shared permanent
/// operand. It is the temporary form of the static block requirement.
pub(in crate::oracle::canonical) fn all_able_blockers_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "all")
        && word_at(cursor, 1, "creatures")
        && word_at(cursor, 2, "able")
        && word_at(cursor, 3, "to")
        && word_at(cursor, 4, "block")
}

pub(in crate::oracle::canonical) fn recognize_all_able_blockers(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &super::EffectRecognitionContext,
) -> MachineResult<TemporaryKeywordGrantNode<PermanentOperandNode>> {
    cursor.enter("effect.lure.blockers");
    cursor.consume_phrase(&["all", "creatures", "able", "to", "block"])?;
    cursor.enter("effect.lure.attacker");
    let objects =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    cursor.enter("effect.lure.duration");
    let duration =
        recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?;
    cursor.require(
        duration != EffectDurationNode::Indefinite,
        "a duration for the block requirement (`this turn`)",
    )?;
    cursor.enter("effect.lure.do-so");
    cursor.consume_phrase(&["do", "so"])?;
    Ok(TemporaryKeywordGrantNode {
        objects,
        keywords: vec![GrantedKeyword::AllMustBlockIfAble],
        abilities: Vec::new(),
        duration,
    })
}

#[cfg(test)]
#[path = "combat_restriction_tests.rs"]
mod tests;
