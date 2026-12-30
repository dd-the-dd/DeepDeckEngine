//! `copy TARGET` over a stack object (CR 707.10): the copy is created on the
//! stack under the ability controller's control. The target slot and its
//! spell/stack-item predicate are the same children used by `counter`.
//!
//! `You may choose new targets for the copy.` (CR 707.10c) is not an action:
//! it amends the copy instruction of the preceding sentence and is validated
//! against that typed antecedent by the enclosing sequence.
//!
//! ```text
//! Copy     := "copy" OBJECT [COUNT] [EXCEPT] ["and" NEW-TARGETS]
//! OBJECT   := TARGET-LIST                       (declared stack object)
//!           | "that spell" | "it"               (the spell a cast record binds)
//!           | "this spell" | "it"               (the source spell itself)
//!           | "that spell" ["or ability"]       (a declared stack target or
//!                                                the targeting event's object)
//!           | "the next" SPELLS "you cast this turn when you cast it"
//!                                               (the spell the created
//!                                                next-cast trigger binds)
//! COUNT    := "twice" | "thrice" | N "times"    (literal copies)
//!           | "X" "times" | "for each" COUNTABLE (the shared quantity slot,
//!                                                evaluated at resolution)
//!           | "for each other" QUERY ["that"] OBJECT "could target"
//!                                               (one copy per other legal
//!                                                target, CR 707.10c)
//! ```
//!
//! A copy for each other object its spell could target is distributed by
//! the following sentence `Each copy targets a different one of those
//! NOUNS.`, which amends it like the new-targets permission does.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    TargetCardinality, TargetListNode, TokenCopyExceptionsNode, recognize_copy_exceptions,
    recognize_target_list, stack_domain_selector_supported,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CopyStackObjectEffectNode {
    /// The declared stack-object target; empty when `event_spell` is set.
    pub target: TargetListNode,
    /// `copy that spell` / `copy it`: the spell the triggering cast record
    /// binds (CR 707.10), like `counter that spell`.
    pub event_spell: bool,
    /// `copy this spell` while the spell itself resolves (CR 707.10): the
    /// resolving spell, not a cast record. Exclusive with `event_spell`.
    pub resolving_spell: bool,
    /// Set only by the following new-targets sentence (CR 707.10c).
    pub may_choose_new_targets: bool,
    /// `twice`, `three times`: how many copies one instruction creates,
    /// each an ordinary copy of the same object (CR 707.10).
    pub count: i64,
    /// `X times`, `for each COUNTABLE`: a variable number of copies, the
    /// shared numeric expression evaluated as the instruction resolves.
    /// `count` is then unused.
    pub variable_count: Option<super::NumericExpression>,
    /// `, except the copy isn't legendary` (CR 707.9b, 707.10): the
    /// copiable-value exceptions of every copy, read by the shared reader.
    pub exceptions: TokenCopyExceptionsNode,
    /// `target triggered ability you control`: the controller relation of
    /// a stack-item target (CR 113.8, 115.1).
    pub controller: Option<super::ObjectControllerScope>,
    /// `copy that spell [or ability]` naming a stack object another binding
    /// of the frame or program proved (`Choose target instant or sorcery
    /// spell. Copy that spell`, CR 608.2c): the target list is then empty
    /// and neither `event_spell` nor `resolving_spell` is set.
    pub bound: Option<super::BoundStackObjectNode>,
    /// `copy the next instant spell you cast this turn when you cast it`
    /// (CR 603.7c): the instruction is performed by the created trigger of
    /// that next cast, whose cast record binds the copied spell
    /// (`event_spell`). The enclosing sequence governs exactly this action
    /// with the rule (`EffectCreatedRuleNode::next_spell_cast_this_turn`).
    pub created_rule: Option<super::EffectCreatedRuleNode>,
    /// `for each other QUERY that spell could target`: one copy for each
    /// other object the copied spell's one target could be changed to,
    /// each copy targeting a different one of them (CR 707.10c).
    pub per_target: Option<CopyPerTargetNode>,
}

/// `for each other QUERY [that] OBJECT could target. Each copy targets a
/// different one of those NOUNS.`: the objects each copy targets one of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CopyPerTargetNode {
    /// The other objects, read by the shared object query.
    pub objects: super::ObjectQueryNode,
    /// The lowercased words the query was written with: the plural anaphor
    /// of the distribution sentence restates one of its nouns.
    pub nouns: Vec<String>,
    /// Set by the distribution sentence `Each copy targets a different one
    /// of those NOUNS.`; a copy count without it is refused when lowered.
    pub distributed: bool,
}

/// `you control` after a stack-ability target: the stack-item selector
/// reads the controller relation with its other qualifiers (`target
/// activated or triggered ability you control from a colorless source`);
/// the copy parent lifts the ability controller out of the selector into
/// its own controller field, the candidate restriction its lowering writes
/// (CR 113.8, 115.1). Another controller relation stays a selector operand.
fn lift_stack_item_controller(target: &mut TargetListNode) -> Option<super::ObjectControllerScope> {
    let [slot] = target.slots.as_mut_slice() else {
        return None;
    };
    let super::TargetSelector::StackItem(predicate) = &mut slot.selector else {
        return None;
    };
    let super::StackItemPredicate::Intersection(operands) = predicate else {
        return None;
    };
    let index = operands.iter().position(|operand| {
        *operand
            == super::StackItemPredicate::Controller(
                super::ObjectControllerScope::AbilityController,
            )
    })?;
    operands.remove(index);
    if operands.len() == 1 {
        *predicate = operands.pop().expect("one remaining stack-item operand");
    }
    Some(super::ObjectControllerScope::AbilityController)
}

/// `and you may choose new targets for the copy` coordinated with the copy
/// instruction itself (CR 707.10c).
fn recognize_coordinated_new_targets(
    cursor: &mut OracleTokenCursor<'_>,
    node: &mut CopyStackObjectEffectNode,
) -> MachineResult<()> {
    let mut probe = cursor.clone();
    if !(probe
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
        && probe.consume("and").is_ok()
        && (new_targets_permission_starts(&probe) || shared_subject_new_targets_starts(&probe)))
    {
        return Ok(());
    }
    cursor.enter("effect.copy-stack-object.coordinated-new-targets");
    cursor.consume("and")?;
    // `copy it and you may choose new targets for the copy`: a written
    // subject of the coordinated permission names the copy instruction's
    // own player, the `you` of the clause that copies (CR 707.10c).
    if new_targets_permission_starts(cursor) {
        cursor.enter("effect.copy-stack-object.coordinated-new-targets.subject");
        let (width, written) = cursor.require_value(
            new_targets_subject(cursor, 0),
            "the player who copied (`you`)",
        )?;
        cursor.require(
            written == CopyingPlayer::Controller,
            "a coordinated new-targets permission whose subject is the copying clause's `you`",
        )?;
        cursor.advance_to(cursor.position() + width)?;
        return recognize_new_targets_permission(cursor, node, Some(CopyingPlayer::Controller), 0);
    }
    recognize_new_targets_permission(cursor, node, None, 0)
}

/// `, except ...` after the copied object and its count.
fn recognize_stack_copy_exceptions(
    cursor: &mut OracleTokenCursor<'_>,
    plural: bool,
) -> MachineResult<TokenCopyExceptionsNode> {
    if cursor.peek() == Some(",")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("except"))
    {
        cursor.enter("effect.copy-stack-object.exceptions");
        return recognize_copy_exceptions(cursor, plural);
    }
    Ok(TokenCopyExceptionsNode::default())
}

/// The largest literal number of copies one copy instruction creates.
const MAXIMUM_STACK_COPIES: i64 = 10;

/// The number of copies one instruction creates.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CopyCount {
    Literal(i64),
    Variable(super::NumericExpression),
}

/// `X times` / `for each COUNTABLE` after the copied object: the shared
/// quantity slot (CR 107.3, 608.2h). Other counts are literal.
fn recognize_copy_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CopyCount> {
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("x"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("times"))
    {
        cursor.enter("effect.copy-stack-object.count.variable");
        cursor.advance_to(cursor.position() + 2)?;
        return Ok(CopyCount::Variable(super::NumericExpression::Atom(
            super::NumericAtom::VariableX,
        )));
    }
    if super::for_each_count_starts(cursor) {
        cursor.enter("effect.copy-stack-object.count.for-each");
        return super::recognize_for_each_count(cursor).map(CopyCount::Variable);
    }
    recognize_literal_copy_count(cursor).map(CopyCount::Literal)
}

impl CopyCount {
    fn split(self) -> (i64, Option<super::NumericExpression>) {
        match self {
            Self::Literal(count) => (count, None),
            // The literal slot is unused once the count is variable.
            Self::Variable(expression) => (1, Some(expression)),
        }
    }

    fn plural(&self) -> bool {
        !matches!(self, Self::Literal(1))
    }
}

/// `twice` / `thrice` / `N times` after the copied object; absent is one
/// copy.
fn recognize_literal_copy_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let count = if word(0, "twice") {
        Some((1, 2))
    } else if word(0, "thrice") {
        Some((1, 3))
    } else if word(1, "times") {
        cursor
            .peek()
            .and_then(super::super::parse_number_word)
            .map(|count| (2, count))
    } else {
        None
    };
    let Some((width, count)) = count else {
        return Ok(1);
    };
    cursor.enter("effect.copy-stack-object.count");
    cursor.require(
        (2..=MAXIMUM_STACK_COPIES).contains(&count),
        "a literal number of copies within the copy bound",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    Ok(count)
}

/// `that spell` / `it` naming the spell a cast record binds. An object
/// antecedent keeps priority for `it` and is never reinterpreted.
fn event_spell_object_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let environment = cursor.binding_environment()?;
    if !environment.frame.event_spell {
        return None;
    }
    let word = |delta: usize, expected: &str| {
        cursor
            .peek_ahead(offset + delta)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    // `the spell`: the one spell the cast record binds, named by its
    // definite description (`copy the spell for each other creature ...`).
    if (word(0, "that") || word(0, "the")) && word(1, "spell") && !word(2, "or") {
        Some(2)
    } else if word(0, "it") && environment.object.is_none() {
        Some(1)
    } else {
        None
    }
}

/// The spell the ability is written on, as a stack object (CR 707.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceSpellRole {
    /// `When you cast this spell, copy it|this spell`: the cast record of the
    /// source spell binds it (CR 601.2i), as the event spell of a cast.
    CastRecord,
    /// `copy this spell` in the spell's own effect: the resolving spell.
    Resolving,
}

/// `this spell`, or `it` without any lexical object antecedent in the
/// source spell's own cast trigger. A permanent antecedent keeps `it`.
fn source_spell_object_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, SourceSpellRole)> {
    let word = |delta: usize, expected: &str| {
        cursor
            .peek_ahead(offset + delta)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let environment = cursor.binding_environment();
    let cast_record = environment.is_some_and(|environment| environment.frame.source_spell_cast);
    if word(0, "this") && word(1, "spell") {
        return Some((
            2,
            if cast_record {
                SourceSpellRole::CastRecord
            } else {
                SourceSpellRole::Resolving
            },
        ));
    }
    (word(0, "it")
        && cast_record
        && environment.is_some_and(|environment| {
            environment.object.is_none() && environment.frame.event_object.is_none()
        }))
    .then_some((1, SourceSpellRole::CastRecord))
}

pub(in crate::oracle::canonical) fn copy_stack_object_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("copy"))
        && (cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("target"))
            || event_spell_object_at(cursor, 1).is_some()
            || source_spell_object_at(cursor, 1).is_some()
            || bound_stack_object_starts(cursor, 1)
            || next_spell_copy_relation(cursor, 1).is_some())
}

/// The words closing a copy of the controller's next matching cast: the
/// cast relation, its period and the restated moment of the copy (`you
/// cast this turn when you cast it`, CR 603.7c).
const NEXT_SPELL_COPY_RELATION: [&str; 8] =
    ["you", "cast", "this", "turn", "when", "you", "cast", "it"];

/// `the next SPELLS you cast this turn when you cast it` at `offset`: the
/// offset of the closing relation from the cursor. Lexical lookahead within
/// the sentence; the spell query between is read by the shared query.
fn next_spell_copy_relation(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if !words_at(cursor, offset, &["the", "next"]) {
        return None;
    }
    (offset + 3..)
        .take_while(|at| {
            cursor
                .peek_ahead(*at)
                .is_some_and(|raw| raw != "." && raw != "," && raw != "(")
        })
        .find(|at| words_at(cursor, *at, &NEXT_SPELL_COPY_RELATION))
}

/// `copy the next SPELLS you cast this turn when you cast it` once `copy`
/// is read: the next matching cast of the controller this turn creates the
/// trigger that performs this copy of the cast spell (CR 603.7c, 707.10).
/// The spell query is the shared object query; the created rule is the one
/// the written `When you next cast SPELLS this turn, copy that spell` reads.
fn recognize_next_spell_copy(
    cursor: &mut OracleTokenCursor<'_>,
    relation: usize,
) -> MachineResult<CopyStackObjectEffectNode> {
    cursor.enter("effect.copy-stack-object.next-spell");
    let end = cursor.position() + relation;
    cursor.consume_phrase(&["the", "next"])?;
    let query = cursor.bounded(end, |query_cursor| {
        super::recognize_object_noun_query(query_cursor, super::ObjectQueryContext::ORDINARY)?
            .into_spell_cast_query(query_cursor)
    })?;
    cursor.enter("effect.copy-stack-object.next-spell.query");
    cursor.require(
        query.predicate.is_in_domain(super::ObjectKind::Spell)
            && query.caster.is_none()
            && !super::object_predicate_uses_x(&query.predicate),
        "an explicit spell query without its own caster or an undeclared numeric producer",
    )?;
    cursor.enter("effect.copy-stack-object.next-spell.timing");
    cursor.consume_phrase(&NEXT_SPELL_COPY_RELATION)?;
    let mut node = recognize_copy_tail(
        cursor,
        TargetListNode { slots: Vec::new() },
        true,
        false,
        None,
    )?;
    cursor.enter("effect.copy-stack-object.next-spell.count");
    cursor.require(
        node.per_target.is_none(),
        "a copy of the next cast spell without a copy for each other target",
    )?;
    node.created_rule = Some(super::EffectCreatedRuleNode::next_spell_cast_this_turn(
        query.predicate,
    ));
    Ok(node)
}

/// The width of the copied object restated before `could target` and
/// ending just before `at` (`it`, `that spell`, `the spell or ability`).
fn restated_copied_object_width(cursor: &OracleTokenCursor<'_>, at: usize) -> Option<usize> {
    let definite =
        |offset: usize| words_at(cursor, offset, &["that"]) || words_at(cursor, offset, &["the"]);
    if at >= 4 && definite(at - 4) && words_at(cursor, at - 3, &["spell", "or", "ability"]) {
        return Some(4);
    }
    if at >= 2
        && definite(at - 2)
        && (words_at(cursor, at - 1, &["spell"]) || words_at(cursor, at - 1, &["ability"]))
    {
        return Some(2);
    }
    (at >= 1 && words_at(cursor, at - 1, &["it"])).then_some(1)
}

/// `for each other QUERY [that] OBJECT could target` at the cursor: the
/// offset where the query ends. Lexical lookahead within the sentence.
fn per_target_copy_query_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !words_at(cursor, 0, &["for", "each", "other"]) {
        return None;
    }
    let could = (4..)
        .take_while(|at| cursor.peek_ahead(*at).is_some_and(|raw| raw != "."))
        .find(|at| words_at(cursor, *at, &["could", "target"]))?;
    let object = restated_copied_object_width(cursor, could)?;
    let mut end = could - object;
    // `creature you control that the spell could target`: the relativizer
    // before a restated object that does not start with `that` itself.
    if end > 3 && words_at(cursor, end - 1, &["that"]) && !words_at(cursor, end, &["that"]) {
        end -= 1;
    }
    (end > 3).then_some(end)
}

/// `for each other QUERY [that] OBJECT could target` (CR 707.10c, 115.7):
/// one copy for each other object of the shared query that the copied
/// spell's one target could be changed to. The distribution sentence that
/// follows sets `distributed`.
fn recognize_per_target_copies(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
) -> MachineResult<CopyPerTargetNode> {
    cursor.enter("effect.copy-stack-object.per-target");
    let end = cursor.position() + end;
    cursor.consume_phrase(&["for", "each", "other"])?;
    let nouns = (0..end - cursor.position())
        .filter_map(|offset| cursor.peek_ahead(offset))
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    let objects = cursor.bounded(end, super::recognize_object_query)?;
    cursor.enter("effect.copy-stack-object.per-target.restated-object");
    if words_at(cursor, 0, &["that"])
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the") || raw.eq_ignore_ascii_case("it"))
    {
        cursor.consume("that")?;
    }
    let width = cursor.require_value(
        (1..=4)
            .find(|at| words_at(cursor, *at, &["could", "target"]))
            .and_then(|at| restated_copied_object_width(cursor, at).filter(|width| *width == at)),
        "the copied spell restated as the subject of `could target`",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    cursor.consume_phrase(&["could", "target"])?;
    Ok(CopyPerTargetNode {
        objects,
        nouns,
        distributed: false,
    })
}

/// `that spell [or ability]` at `offset` while the program declared a
/// stack-object target or the frame is a targeting event: the anaphor the
/// shared resolver (`resolve_bound_stack_object`) binds. Lookahead only.
fn bound_stack_object_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let mut probe = cursor.clone();
    if probe.advance_to(probe.position() + offset).is_err() {
        return false;
    }
    super::stack_object_nominal_at(&probe).is_some()
        && cursor.binding_environment().is_some_and(|environment| {
            environment.frame.targeting_stack
                || environment
                    .declared_target
                    .as_ref()
                    .is_some_and(|declared| {
                        super::stack_domain_selector_supported(&declared.selector)
                    })
                || super::step_stack_target(environment).is_some()
        })
}

/// The instruction once its object is known: count, exceptions and a
/// coordinated new-targets permission.
fn recognize_copy_tail(
    cursor: &mut OracleTokenCursor<'_>,
    target: TargetListNode,
    event_spell: bool,
    resolving_spell: bool,
    controller: Option<super::ObjectControllerScope>,
) -> MachineResult<CopyStackObjectEffectNode> {
    // `for each other QUERY that spell could target` is no countable: the
    // copies are counted by the copied spell's other legal targets.
    let per_target = match per_target_copy_query_end(cursor) {
        Some(end) => Some(recognize_per_target_copies(cursor, end)?),
        None => None,
    };
    let count = if per_target.is_some() {
        CopyCount::Literal(1)
    } else {
        recognize_copy_count(cursor)?
    };
    let exceptions =
        recognize_stack_copy_exceptions(cursor, count.plural() || per_target.is_some())?;
    let (count, variable_count) = count.split();
    let mut node = CopyStackObjectEffectNode {
        target,
        event_spell,
        resolving_spell,
        may_choose_new_targets: false,
        count,
        variable_count,
        exceptions,
        controller,
        bound: None,
        created_rule: None,
        per_target,
    };
    recognize_coordinated_new_targets(cursor, &mut node)?;
    Ok(node)
}

pub(in crate::oracle::canonical) fn recognize_copy_stack_object_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CopyStackObjectEffectNode> {
    cursor.enter("effect.copy-stack-object.action");
    cursor.consume("copy")?;
    // A declared stack-object target or a targeting event's object is the
    // nearer antecedent of `that spell` (CR 608.2c); the shared resolver
    // proves the nominal and falls back to the cast record itself.
    if bound_stack_object_starts(cursor, 0)
        && let Some((width, nominal)) = super::stack_object_nominal_at(cursor)
    {
        cursor.enter("effect.copy-stack-object.bound-object");
        let operand = super::resolve_bound_stack_object(cursor, nominal)?;
        cursor.advance_to(cursor.position() + width)?;
        let empty = TargetListNode { slots: Vec::new() };
        return match operand {
            super::BoundStackOperand::EventSpell => {
                recognize_copy_tail(cursor, empty, true, false, None)
            }
            super::BoundStackOperand::Bound(bound) => {
                let mut node = recognize_copy_tail(cursor, empty, false, false, None)?;
                node.bound = Some(bound);
                Ok(node)
            }
        };
    }
    if let Some(relation) = next_spell_copy_relation(cursor, 0) {
        return recognize_next_spell_copy(cursor, relation);
    }
    if let Some(width) = event_spell_object_at(cursor, 0) {
        cursor.enter("effect.copy-stack-object.event-spell");
        cursor.advance_to(cursor.position() + width)?;
        return recognize_copy_tail(
            cursor,
            TargetListNode { slots: Vec::new() },
            true,
            false,
            None,
        );
    }
    if let Some((width, role)) = source_spell_object_at(cursor, 0) {
        cursor.enter("effect.copy-stack-object.source-spell");
        cursor.advance_to(cursor.position() + width)?;
        return recognize_copy_tail(
            cursor,
            TargetListNode { slots: Vec::new() },
            role == SourceSpellRole::CastRecord,
            role == SourceSpellRole::Resolving,
            None,
        );
    }
    cursor.enter("effect.copy-stack-object.target");
    let mut target = recognize_target_list(cursor)?;
    cursor.enter("effect.copy-stack-object.target-domain");
    let [slot] = target.slots.as_slice() else {
        return Err(cursor.fail("exactly one target slot for a copy effect"));
    };
    cursor.require(
        slot.cardinality == TargetCardinality::EXACTLY_ONE,
        "exactly one required stack-object target",
    )?;
    cursor.require(
        stack_domain_selector_supported(&slot.selector),
        "a spell or stack-item selector",
    )?;
    let controller = lift_stack_item_controller(&mut target);
    recognize_copy_tail(cursor, target, false, false, controller)
}

/// The player who copies: the controller of the copy a new-targets
/// permission names (CR 707.10, 707.10c). The permission's written subject
/// must name the same player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CopyingPlayer {
    /// The ability's controller (`copy that spell`, `you may copy it`).
    Controller,
    /// One other player who performs the copy (`that player copies it`,
    /// `they may copy this spell`, CR 608.2c).
    OnePerformer,
    /// Every member of a player set, each copying once (`each other player
    /// copies that spell`, CR 101.4).
    EachPerformer,
}

/// The copying player a performer names (`performer.rs`): a set of players
/// copies once per member, any other performer is one player.
fn performer_copier(performer: &super::PerformerNode) -> CopyingPlayer {
    match performer {
        super::PerformerNode::Population { .. }
        | super::PerformerNode::FilteredPopulation(_)
        | super::PerformerNode::DeclaredPlayers { .. }
        | super::PerformerNode::BoundPlayers(_)
        | super::PerformerNode::EachAffectedObject { .. } => CopyingPlayer::EachPerformer,
        super::PerformerNode::Player(_)
        | super::PerformerNode::SeatNeighbor(_)
        | super::PerformerNode::Chosen { .. }
        | super::PerformerNode::LinkedExileOwner
        | super::PerformerNode::DamageSourceController
        | super::PerformerNode::TurnPlayer
        | super::PerformerNode::EnchantedPlayer => CopyingPlayer::OnePerformer,
    }
}

/// The copy instruction a following new-targets sentence amends and the
/// player who copies: the last action written before it, through the
/// program wrappers that only gate that action (`you may copy it`, `If you
/// do, copy that spell`, CR 608.2c) and through a performer (`that player
/// copies it`), whose own `you` is the performer.
pub(in crate::oracle::canonical) fn last_copy_instruction_mut(
    effects: &mut [super::LocalEffectNode],
) -> Option<(&mut CopyStackObjectEffectNode, CopyingPlayer)> {
    match effects.last_mut()? {
        super::LocalEffectNode::CopyStackObject(copy) => Some((copy, CopyingPlayer::Controller)),
        super::LocalEffectNode::OptionalSequence(sequence) => {
            last_copy_instruction_mut(&mut sequence.effects)
        }
        super::LocalEffectNode::Performed(performed) => {
            let copier = performer_copier(&performed.performer);
            // The performed action is read in the performer's person: its
            // controller copy is the performer's.
            last_copy_instruction_mut(std::slice::from_mut(performed.effect.as_mut()))
                .filter(|(_, inner)| *inner == CopyingPlayer::Controller)
                .map(|(copy, _)| (copy, copier))
        }
        _ => None,
    }
}

/// Every copy instruction of `effects` in written order, with the player who
/// copies, read through the same containers as [`last_copy_instruction_mut`].
fn copy_instructions_mut(
    effects: &mut [super::LocalEffectNode],
) -> Vec<(&mut CopyStackObjectEffectNode, CopyingPlayer)> {
    let mut copies = Vec::new();
    for effect in effects {
        match effect {
            super::LocalEffectNode::CopyStackObject(copy) => {
                copies.push((copy, CopyingPlayer::Controller));
            }
            super::LocalEffectNode::OptionalSequence(sequence) => {
                copies.extend(copy_instructions_mut(&mut sequence.effects));
            }
            super::LocalEffectNode::Performed(performed) => {
                let copier = performer_copier(&performed.performer);
                copies.extend(
                    copy_instructions_mut(std::slice::from_mut(performed.effect.as_mut()))
                        .into_iter()
                        .filter(|(_, inner)| *inner == CopyingPlayer::Controller)
                        .map(|(copy, _)| (copy, copier)),
                );
            }
            _ => {}
        }
    }
    copies
}

/// `You may choose new targets for the copies.` after a program whose last
/// copy instruction makes one copy (`copy it if ..., then copy it if ...`):
/// the plural names every copy instruction of the same copying player
/// before it (CR 707.10c), each amended with the permission. Any other
/// shape is [`recognize_copy_new_targets_amendment`] of the last copy.
///
/// `sentence_start` is the first effect of the sentence just closed. When
/// that sentence continues after its copy instruction (`Copy target instant
/// or sorcery spell, then return it to its owner's hand. You may choose new
/// targets for the copy.`), its one copy instruction is still the copy the
/// permission names (CR 707.10c); two copies in it, or none, leave `the
/// copy` without a single antecedent.
pub(in crate::oracle::canonical) fn recognize_program_copy_new_targets_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut [super::LocalEffectNode],
    sentence_start: usize,
) -> MachineResult<()> {
    if copy_distribution_amendment_starts(cursor) {
        return recognize_copy_distribution_amendment(
            cursor,
            last_copy_instruction_mut(effects).map(|(copy, _)| copy),
        );
    }
    // The permission amends the sentence just closed: its last effect must
    // be the copy instruction (`Copy it. Draw a card. You may choose new
    // targets for the copy.` names no copy of the closed sentence), or that
    // sentence's single copy instruction followed by its continuation.
    if last_copy_instruction_mut(effects).is_none() {
        let sentence = effects.get_mut(sentence_start..).unwrap_or_default();
        let mut copies = copy_instructions_mut(sentence);
        let gapped = match copies.len() {
            1 => copies.pop(),
            _ => None,
        };
        if gapped.is_some() {
            cursor.enter("effect.copy-stack-object.new-targets.sentence-copy");
        }
        return recognize_copy_new_targets_amendment(cursor, gapped);
    }
    let mut copies = copy_instructions_mut(effects);
    let Some((last, copier)) = copies.pop() else {
        return recognize_copy_new_targets_amendment(cursor, None);
    };
    let singular = last.count == 1 && last.variable_count.is_none();
    // The copies noun ends the permission sentence (`... for the copies`);
    // only a written plural over single copies names siblings.
    let plural_written = (0..8)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some_and(|raw| raw != "."))
        .any(|offset| words_at(cursor, offset, &["copies"]));
    // `the copies` over single copies and an earlier multi-copy of the same
    // copier would silently leave that one out: refuse the mixed reading.
    let mixed_counts = copies.iter().any(|(copy, written)| {
        *written == copier
            && !copy.may_choose_new_targets
            && (copy.count != 1 || copy.variable_count.is_some())
    });
    if singular && plural_written && mixed_counts {
        cursor.enter("effect.copy-stack-object.new-targets.copies");
        return Err(cursor.fail("`the copies` over copies of one count"));
    }
    let mut siblings = copies
        .into_iter()
        .filter(|(copy, written)| {
            *written == copier
                && copy.count == 1
                && copy.variable_count.is_none()
                && !copy.may_choose_new_targets
        })
        .map(|(copy, _)| copy)
        .collect::<Vec<_>>();
    if !(singular && plural_written && !siblings.is_empty()) {
        return recognize_copy_new_targets_amendment(cursor, Some((last, copier)));
    }
    cursor.enter("effect.copy-stack-object.new-targets.copies");
    recognize_new_targets_amendment_over(cursor, last, copier, siblings.len())?;
    for sibling in &mut siblings {
        sibling.may_choose_new_targets = true;
    }
    Ok(())
}

/// [`last_copy_instruction_mut`] over a program whose last written sentence
/// holds the copy instruction.
pub(in crate::oracle::canonical) fn last_program_copy_instruction_mut(
    program: &mut super::EffectProgramNode,
) -> Option<(&mut CopyStackObjectEffectNode, CopyingPlayer)> {
    match program {
        super::EffectProgramNode::Sequence(sequence) => {
            last_copy_instruction_mut(&mut sequence.effects)
        }
        super::EffectProgramNode::Optional { body, .. } => last_program_copy_instruction_mut(body),
        // `If you don't, ...` is the last sentence of its block; only a
        // block without one ends with its body.
        super::EffectProgramNode::Outcome {
            body,
            otherwise: None,
            ..
        } => last_program_copy_instruction_mut(body),
        super::EffectProgramNode::Steps(steps) => {
            last_program_copy_instruction_mut(steps.last_mut()?)
        }
        super::EffectProgramNode::Outcome { .. }
        | super::EffectProgramNode::Alternatives { .. }
        | super::EffectProgramNode::Offer { .. }
        | super::EffectProgramNode::CreatedReplacement { .. }
        | super::EffectProgramNode::OncePerTurn { .. }
        | super::EffectProgramNode::Modal { .. }
        | super::EffectProgramNode::TurnOrder { .. }
        | super::EffectProgramNode::ChosenRepetition { .. }
        | super::EffectProgramNode::ChoiceProcedure(_) => None,
    }
}

fn words_at(cursor: &OracleTokenCursor<'_>, offset: usize, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(delta, word)| {
        cursor
            .peek_ahead(offset + delta)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

/// The width of `choose new targets for` / `choose a new target for` at
/// `offset`: the same permission (CR 707.10c), singular when the copied
/// spell has one target.
fn choose_new_targets_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if words_at(cursor, offset, &["choose", "new", "targets", "for"]) {
        Some(4)
    } else if words_at(cursor, offset, &["choose", "a", "new", "target", "for"]) {
        Some(5)
    } else {
        None
    }
}

/// The written subject of a new-targets permission at `offset`: its width
/// and the copying player it names. `you` is the ability's controller; `they`,
/// `that player` and `the player` name the one player who copied; `each of
/// those players` every member of the copying set (CR 707.10c).
fn new_targets_subject(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, CopyingPlayer)> {
    if words_at(cursor, offset, &["you"]) {
        Some((1, CopyingPlayer::Controller))
    } else if words_at(cursor, offset, &["they"]) {
        Some((1, CopyingPlayer::OnePerformer))
    } else if words_at(cursor, offset, &["that", "player"])
        || words_at(cursor, offset, &["the", "player"])
    {
        Some((2, CopyingPlayer::OnePerformer))
    } else if words_at(cursor, offset, &["each", "of", "those", "players"]) {
        Some((4, CopyingPlayer::EachPerformer))
    } else {
        None
    }
}

/// True at a sentence amending the targets of the copy instruction just
/// closed (CR 707.10c): the new-targets permission, or the distribution of
/// a copy for each other object the spell could target over those objects.
pub(in crate::oracle::canonical) fn copy_new_targets_amendment_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    new_targets_permission_starts(cursor) || copy_distribution_amendment_starts(cursor)
}

/// True at `SUBJECT may choose new targets for` / `SUBJECT may choose a new
/// target for`, the subject being one [`new_targets_subject`] reads.
fn new_targets_permission_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    new_targets_subject(cursor, 0).is_some_and(|(width, _)| {
        words_at(cursor, width, &["may"]) && choose_new_targets_width(cursor, width + 1).is_some()
    })
}

/// The distribution sentence of a copy for each other legal target.
const COPY_DISTRIBUTION: [&str; 7] = ["each", "copy", "targets", "a", "different", "one", "of"];

/// True at `Each copy targets a different one of those NOUNS|them`.
fn copy_distribution_amendment_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    words_at(cursor, 0, &COPY_DISTRIBUTION)
}

/// `Each copy targets a different one of those NOUNS.` (CR 707.10c) after a
/// copy for each other object its spell could target: each copy's target is
/// changed to a different one of those objects. `those NOUNS` restates the
/// nouns of the copy's object query (`those Golems`, `those permanents and
/// players`); `them` names that set directly. The sentence terminator stays
/// with the enclosing sequence.
fn recognize_copy_distribution_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut CopyStackObjectEffectNode>,
) -> MachineResult<()> {
    cursor.enter("effect.copy-stack-object.distribution");
    let copy = antecedent.ok_or_else(|| {
        cursor
            .fail("a copy instruction in the preceding sentence for the distribution of its copies")
    })?;
    let per_target = copy
        .per_target
        .as_mut()
        .filter(|per_target| !per_target.distributed)
        .ok_or_else(|| {
            cursor.fail("a copy for each other object its spell could target, not yet distributed")
        })?;
    cursor.consume_phrase(&COPY_DISTRIBUTION)?;
    cursor.enter("effect.copy-stack-object.distribution.anaphor");
    if words_at(cursor, 0, &["them"]) {
        cursor.consume("them")?;
    } else {
        cursor.consume("those")?;
        let mut nouns = 0;
        while let Some(raw) = cursor.peek().filter(|raw| *raw != ".").map(str::to_owned) {
            let word = raw.to_ascii_lowercase();
            if word != "and" && word != "or" {
                let singular = word.strip_suffix('s').unwrap_or(&word);
                cursor.require(
                    per_target
                        .nouns
                        .iter()
                        .any(|noun| noun == singular || *noun == word),
                    "a plural noun restating the objects each copy targets one of",
                )?;
                nouns += 1;
            }
            cursor.consume(&raw)?;
        }
        cursor.require(nouns > 0, "the objects each copy targets one of")?;
    }
    per_target.distributed = true;
    Ok(())
}

/// `may choose a new target for ...` after `and`: the permission shares the
/// copying player as its subject (`they may copy this spell and may choose
/// a new target for that copy`).
fn shared_subject_new_targets_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    words_at(cursor, 0, &["may"]) && choose_new_targets_width(cursor, 1).is_some()
}

/// Reads `SUBJECT may choose new targets for the copy|copies.` and applies
/// it to the copy instruction it follows. The subject names the player who
/// copied (CR 707.10c): `you` the controller's copy, `that player` / `they`
/// one performer's, `each of those players` a player set's. The noun agrees
/// with the number of copies the instruction creates; the sentence
/// terminator stays with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_copy_new_targets_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<(&mut CopyStackObjectEffectNode, CopyingPlayer)>,
) -> MachineResult<()> {
    if copy_distribution_amendment_starts(cursor) {
        return recognize_copy_distribution_amendment(cursor, antecedent.map(|(copy, _)| copy));
    }
    cursor.enter("effect.copy-stack-object.new-targets");
    let (antecedent, copier) = antecedent.ok_or_else(|| {
        cursor.fail("a copy instruction in the preceding sentence for the new-targets permission")
    })?;
    recognize_new_targets_amendment_over(cursor, antecedent, copier, 0)
}

/// The amendment's subject and permission once its copy instruction is
/// known; `sibling_copies` earlier single copies share the plural noun.
fn recognize_new_targets_amendment_over(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: &mut CopyStackObjectEffectNode,
    copier: CopyingPlayer,
    sibling_copies: usize,
) -> MachineResult<()> {
    cursor.enter("effect.copy-stack-object.new-targets.subject");
    let (width, written) = cursor.require_value(
        new_targets_subject(cursor, 0),
        "the player who copied (`you`, `that player`, `they`, `each of those players`)",
    )?;
    cursor.require(
        written == copier,
        "a new-targets permission whose subject is the player who copied",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    recognize_new_targets_permission(cursor, antecedent, Some(copier), sibling_copies)
}

/// `may choose new targets for the copy|copies` once its subject is read
/// (or shared with the copy instruction, `copier` then `None`).
fn recognize_new_targets_permission(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: &mut CopyStackObjectEffectNode,
    copier: Option<CopyingPlayer>,
    sibling_copies: usize,
) -> MachineResult<()> {
    cursor.enter("effect.copy-stack-object.new-targets.permission");
    cursor.require(
        !antecedent.may_choose_new_targets,
        "one new-targets permission for the copy",
    )?;
    cursor.consume("may")?;
    let width = cursor.require_value(
        choose_new_targets_width(cursor, 0),
        "`choose new targets for` or `choose a new target for`",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("effect.copy-stack-object.new-targets.object");
    // `their copy` is each performer's own copy; the controller's copy is
    // never `their`.
    let possessive = copier.is_some_and(|copier| copier != CopyingPlayer::Controller)
        && words_at(cursor, 0, &["their"]);
    let determiner =
        if words_at(cursor, 0, &["that"]) || words_at(cursor, 0, &["those"]) || possessive {
            cursor.peek().unwrap_or_default().to_owned()
        } else {
            "the".to_string()
        };
    cursor.consume(&determiner)?;
    let plural = antecedent.count != 1
        || antecedent.variable_count.is_some()
        || antecedent.per_target.is_some()
        || sibling_copies > 0;
    cursor.consume(if plural { "copies" } else { "copy" })?;
    antecedent.may_choose_new_targets = true;
    Ok(())
}
