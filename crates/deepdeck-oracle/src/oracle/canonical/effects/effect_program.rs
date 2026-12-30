//! Lower program operators after their ordinary child actions and targets.
use super::super::*;
use super::card_action::LaterLibraryShuffles;

#[cfg(test)]
#[path = "optional_cost_steps_tests.rs"]
mod optional_cost_steps_tests;

#[cfg(test)]
#[path = "optional_action_program_tests.rs"]
mod optional_action_program_tests;

#[cfg(test)]
#[path = "reflexive_action_program_tests.rs"]
mod reflexive_action_program_tests;

pub(in crate::oracle::canonical) fn lower_effect_program(
    cursor: &mut OracleTokenCursor<'_>,
    program: &EffectProgramNode,
) -> MachineResult<LoweredEffectSequence> {
    lower_effect_program_with_context(cursor, program, EffectSequenceLoweringContext::NoExternalX)
}

/// The same program lowering under the caller's numeric-binding policy.
pub(in crate::oracle::canonical) fn lower_effect_program_with_context(
    cursor: &mut OracleTokenCursor<'_>,
    program: &EffectProgramNode,
    context: EffectSequenceLoweringContext,
) -> MachineResult<LoweredEffectSequence> {
    let steps = lower_program_steps(
        cursor,
        program,
        &mut |cursor, sequence, collections| match try_lower_local_effect_sequence_with_collections(
            cursor,
            sequence,
            context,
            collections,
        ) {
            EffectSequenceLoweringAttempt::Lowered(lowered) => Ok(lowered),
            EffectSequenceLoweringAttempt::UnsupportedSupportLimit(failure)
            | EffectSequenceLoweringAttempt::FailedSupport(failure)
            | EffectSequenceLoweringAttempt::FailedInvariant(failure) => Err(failure),
        },
        |failure| failure,
    )?;
    concatenate_program_steps(cursor, steps)
}

/// Lowers every step of a program in written order with the caller's
/// sequence-lowering policy, over one lexical card-collection scope (CR
/// 608.2c): a later sentence reads the cards an earlier sentence observed
/// (`Look at the top three cards of your library. You may put those cards
/// on the bottom ... If you do, ...`, `mill three cards. Then you may pay
/// {1}. If you do, put a card from among those cards into your hand`). The
/// one scope also allocates every compiler-assigned binding of the program,
/// so two sentences never alias one observation.
pub(in crate::oracle::canonical) fn lower_program_steps<E>(
    cursor: &mut OracleTokenCursor<'_>,
    program: &EffectProgramNode,
    lower_with: &mut impl FnMut(
        &mut OracleTokenCursor<'_>,
        &EffectSequenceNode,
        &mut CardCollectionMemory,
    ) -> Result<LoweredEffectSequence, E>,
    program_failure: impl Fn(MachineFailure) -> E,
) -> Result<Vec<LoweredEffectSequence>, E> {
    let steps = program.steps();
    let mut scope = CardCollectionMemory::default();
    let mut lowered = Vec::with_capacity(steps.len());
    // CR 601.2c: the singular targets earlier steps declared, under the
    // step-target keys a later step's references name them with
    // (`inherit_program_step_antecedents`).
    let mut step_targets = Vec::<(TargetBinding, String)>::new();
    let mut step_target_count = 0_usize;
    for (index, step) in steps.iter().enumerate() {
        scope.begin_program_step();
        scope.set_inherited_permanent_targets(step_targets.clone());
        scope.take_exported_permanent_targets();
        scope.set_later_step_shuffles_library(later_program_shuffles(&steps[index + 1..]));
        // A producer whose collection this step or a later one restates
        // (`the milled cards`, `cards revealed this way`) records its
        // observation even when another action intervenes (CR 608.2c).
        scope.set_later_restated(super::card_action::restated_verbs(&steps[index..]));
        let later_reads_cards = steps.get(index + 1).is_some_and(step_reads_observed_cards);
        lowered.push(lower_program_step(
            cursor,
            step,
            &mut scope,
            later_reads_cards,
            &mut *lower_with,
            &program_failure,
        )?);
        // The step's own declarations, matched by the bindings its parser
        // published; a lowering that did not export each of them binds
        // none, so a later reference keeps an explicit lowering failure.
        let declared = program_step_declared_objects(step);
        let exported = scope.take_exported_permanent_targets();
        let all_exported = declared.iter().all(|declared| {
            exported
                .iter()
                .any(|(binding, _)| *binding == declared.binding)
        });
        for (ordinal, declared) in declared.iter().enumerate() {
            if !all_exported {
                break;
            }
            if let Some((_, id)) = exported
                .iter()
                .find(|(binding, _)| *binding == declared.binding)
            {
                step_targets.push((step_target_binding(step_target_count + ordinal), id.clone()));
            }
        }
        step_target_count += declared.len();
    }
    scope.set_inherited_permanent_targets(Vec::new());
    Ok(lowered)
}

/// Whether a program step shuffles a library whenever it runs: a `shuffle`
/// instruction of its sentences, of an optional block of them, or of the
/// action an outcome observes (CR 701.23a). An outcome body runs only on
/// one path and is not counted.
fn program_step_shuffles_a_library(step: &EffectProgramNode) -> LaterLibraryShuffles {
    match step {
        EffectProgramNode::Sequence(sequence)
        | EffectProgramNode::TurnOrder {
            sentence: sequence, ..
        } => LaterLibraryShuffles::of_effects(&sequence.effects),
        EffectProgramNode::Optional { body, .. } | EffectProgramNode::OncePerTurn { body } => {
            program_step_shuffles_a_library(body)
        }
        EffectProgramNode::Outcome {
            producer: OutcomeProducer::Action(action),
            ..
        } => program_step_shuffles_a_library(action),
        EffectProgramNode::Steps(steps) => later_program_shuffles(steps),
        EffectProgramNode::Outcome {
            producer: OutcomeProducer::Cost(_),
            ..
        }
        | EffectProgramNode::Alternatives { .. }
        | EffectProgramNode::Offer { .. }
        | EffectProgramNode::ChoiceProcedure(_)
        | EffectProgramNode::CreatedReplacement { .. }
        // A chosen repetition may be performed no time at all.
        | EffectProgramNode::ChosenRepetition { .. }
        | EffectProgramNode::Modal { .. } => LaterLibraryShuffles::default(),
    }
}

/// The libraries the given later program steps shuffle.
fn later_program_shuffles(steps: &[EffectProgramNode]) -> LaterLibraryShuffles {
    steps
        .iter()
        .map(program_step_shuffles_a_library)
        .fold(LaterLibraryShuffles::default(), LaterLibraryShuffles::or)
}

/// Whether the first card action a program step lowers reads the observed
/// card collection through a lexical reference or a selection from among it.
/// A resolution cost reads no cards: its outcome body is the reader.
pub(in crate::oracle::canonical) fn step_reads_observed_cards(step: &EffectProgramNode) -> bool {
    let sequence = match step {
        EffectProgramNode::Sequence(sequence)
        | EffectProgramNode::TurnOrder {
            sentence: sequence, ..
        } => sequence,
        EffectProgramNode::Optional { body, .. }
        | EffectProgramNode::Outcome {
            producer: OutcomeProducer::Cost(_),
            body,
            ..
        }
        | EffectProgramNode::OncePerTurn { body }
        | EffectProgramNode::ChosenRepetition { body } => return step_reads_observed_cards(body),
        EffectProgramNode::Outcome {
            producer: OutcomeProducer::Action(action),
            ..
        } => return step_reads_observed_cards(action),
        EffectProgramNode::Steps(steps) => {
            return steps.first().is_some_and(step_reads_observed_cards);
        }
        EffectProgramNode::Alternatives { .. }
        | EffectProgramNode::Offer { .. }
        | EffectProgramNode::ChoiceProcedure(_)
        | EffectProgramNode::CreatedReplacement { .. }
        | EffectProgramNode::Modal { .. } => return false,
    };
    super::effect_sequence::next_action_reads_observed_cards(&sequence.effects)
}

/// Lowers one program step with the caller's sequence-lowering policy over
/// the program's lexical scope. Every written sentence is lowered once; an
/// outcome action owns two sentences. `later_reads_cards`: the next step
/// reads the cards this step observes, so its last observing action records
/// them.
fn lower_program_step<E>(
    cursor: &mut OracleTokenCursor<'_>,
    step: &EffectProgramNode,
    scope: &mut CardCollectionMemory,
    later_reads_cards: bool,
    lower_with: &mut impl FnMut(
        &mut OracleTokenCursor<'_>,
        &EffectSequenceNode,
        &mut CardCollectionMemory,
    ) -> Result<LoweredEffectSequence, E>,
    program_failure: impl Fn(MachineFailure) -> E,
) -> Result<LoweredEffectSequence, E> {
    // `PROGRAM. Do this only once each turn.`: the program's own steps are
    // lowered as usual, then its one optional instruction is limited.
    if let EffectProgramNode::OncePerTurn { body } = step {
        let inner_steps = body.steps();
        let outer_later_shuffles = scope.later_step_shuffles_library();
        let mut steps = Vec::new();
        for (index, inner) in inner_steps.iter().enumerate() {
            if index > 0 {
                scope.begin_program_step();
            }
            scope.set_later_step_shuffles_library(
                outer_later_shuffles.or(later_program_shuffles(&inner_steps[index + 1..])),
            );
            let reads = inner_steps
                .get(index + 1)
                .map_or(later_reads_cards, step_reads_observed_cards);
            steps.push(lower_unlimited_program_step(
                cursor,
                inner,
                scope,
                reads,
                &mut *lower_with,
                &program_failure,
            )?);
        }
        let lowered = concatenate_program_steps(cursor, steps).map_err(&program_failure)?;
        return limit_once_each_turn(cursor, lowered).map_err(program_failure);
    }
    lower_unlimited_program_step(
        cursor,
        step,
        scope,
        later_reads_cards,
        lower_with,
        program_failure,
    )
}

/// The id a once-each-turn rider records its performed instruction under;
/// the runtime keys it by the ability's source object and rule.
const ONCE_EACH_TURN_ID: &str = "doThisOnlyOnceEachTurn";

/// Marks the one optional instruction of a lowered program as performable
/// once each turn (`oncePerTurn`). The instruction may sit inside the
/// program's conditionals (`if this creature is tapped, you may untap it`);
/// an optional instruction nested in another optional one is the outer
/// one's part. No optional instruction, or more than one, is an explicit
/// failure: the rider would limit nothing, or an ambiguous instruction.
fn limit_once_each_turn(
    cursor: &mut OracleTokenCursor<'_>,
    mut lowered: LoweredEffectSequence,
) -> MachineResult<LoweredEffectSequence> {
    fn mark(effect: &mut Value, limited: &mut usize) {
        let kind = effect["kind"].as_str().map(str::to_owned);
        match kind.as_deref() {
            Some("optionalEffects" | "optionalAction" | "optionalPayCostPerformEffects") => {
                effect["oncePerTurn"] = json!(ONCE_EACH_TURN_ID);
                *limited += 1;
            }
            Some("conditional" | "conditionalEffect") => {
                for key in ["then", "else"] {
                    if let Some(branch) = effect.get_mut(key).and_then(Value::as_array_mut) {
                        branch.iter_mut().for_each(|effect| mark(effect, limited));
                    }
                }
            }
            _ => {}
        }
    }
    cursor.enter("lower.program.once-each-turn");
    let mut limited = 0;
    lowered
        .effects
        .iter_mut()
        .for_each(|effect| mark(effect, &mut limited));
    cursor.require(
        limited == 1,
        "exactly one optional instruction that `Do this only once each turn` limits",
    )?;
    Ok(lowered)
}

/// One program step other than a once-each-turn rider (whose body is never
/// itself limited).
fn lower_unlimited_program_step<E>(
    cursor: &mut OracleTokenCursor<'_>,
    step: &EffectProgramNode,
    scope: &mut CardCollectionMemory,
    later_reads_cards: bool,
    lower_with: &mut impl FnMut(
        &mut OracleTokenCursor<'_>,
        &EffectSequenceNode,
        &mut CardCollectionMemory,
    ) -> Result<LoweredEffectSequence, E>,
    program_failure: impl Fn(MachineFailure) -> E,
) -> Result<LoweredEffectSequence, E> {
    // The card-collection scope spans the program's steps, but a player
    // target is inherited only by the outcome sentences of its own producer
    // (and a sequence's own `you may` sentence): each step starts without
    // the player targets an earlier step published.
    scope.set_inherited_player_targets(Vec::new());
    if let EffectProgramNode::Outcome {
        permission,
        producer: OutcomeProducer::Action(action),
        outcome,
        body,
        otherwise,
        scope: producer_scope,
        result,
        result_each_object,
        guard,
    } = step
    {
        // The producer reads the antecedents of the earlier sentences (CR
        // 608.2c). `If you do` reads the cards the performed instruction
        // observed (`you may exile target creature. If you do, return that
        // card ...`); `If you don't` and the complement of `If you do` read
        // the antecedents before the instruction, or, when the producer also
        // runs earlier sentences (`ProducerScope::FinalInstruction`), the
        // ones those sentences left. A reflexive ability is its own
        // resolution and reads no observation of this one (CR 603.12).
        let before = scope.clone();
        // A declined body after a producer that also runs earlier sentences
        // reads the cards those sentences observed (`exile up to one other
        // target creature. At the beginning of the next end step, you may
        // pay {3}{B}. If you don't, return that card ...`).
        let body_reads_producer_cards = match (outcome, producer_scope) {
            (PerformanceOutcome::Performed, _)
            | (PerformanceOutcome::Declined, ProducerScope::FinalInstruction) => true,
            _ => false,
        };
        scope.set_continuation_reads_cards(
            body_reads_producer_cards
                && super::effect_sequence::reads_card_collection_reference(
                    &body.inner_sequence().effects,
                ),
        );
        // `you may exile NAME. If you do, return him to the battlefield
        // transformed`: the producer's exile of the source binds the card
        // the body returns (CR 400.7).
        scope.set_continuation_returns_source(
            *outcome == PerformanceOutcome::Performed
                && body
                    .inner_sequence()
                    .effects
                    .iter()
                    .any(super::effect_sequence::returns_source_from_exile),
        );
        let producer = action.inner_sequence();
        // The producer's closing payment (`you may pay {3}{B}`) observes no
        // cards: the body reads what the action before it observed.
        if *producer_scope == ProducerScope::FinalInstruction {
            scope.set_continuation_transparent_tail(
                producer
                    .effects
                    .iter()
                    .rev()
                    .take_while(|effect| is_payment_instruction(effect))
                    .count(),
            );
        }
        let action = lower_with(cursor, producer, scope);
        scope.set_continuation_reads_cards(false);
        scope.set_continuation_returns_source(false);
        let mut action = action?;
        // Every outcome sentence names the producer's player targets (`If
        // you don't, that player ...`, CR 608.2c), whatever card scope it
        // reads.
        let producer_players = scope.inherited_player_targets();
        let produced = scope.clone();
        let unperformed = match producer_scope {
            ProducerScope::Sentence => &before,
            ProducerScope::FinalInstruction => &produced,
        };
        match outcome {
            PerformanceOutcome::Performed => {}
            PerformanceOutcome::Declined => scope.restore_scope(unperformed),
            PerformanceOutcome::Reflexive => scope.clear_antecedent(),
        }
        scope.set_inherited_player_targets(producer_players.clone());
        // `When you do, choose one — ...`: a modal reflexive body is the
        // shared modal lowering (its `chooseModes` declaration becomes the
        // reflexive ability's own, CR 603.12, 700.2b).
        let mut body = match body.as_ref() {
            EffectProgramNode::Modal { modal, .. } => {
                lower_effect_sequence_modal(cursor, modal).map_err(&program_failure)?
            }
            _ => lower_with(cursor, body.inner_sequence(), scope)?,
        };
        // `If you do, ... that creature's power`: the body's reads of the
        // object the instruction selected or moved name its recording.
        cursor.enter("lower.program.outcome.producer-result");
        resolve_prior_step_result_readers(producer, &mut action.effects, &mut body.effects)
            .and_then(|()| resolve_prior_step_target_readers(&action.decisions, &mut body.effects))
            // `If you do, draw that many cards`: the body's restated amount
            // names the instruction's recorded quantity (CR 608.2c, 603.12).
            .and_then(|()| {
                resolve_prior_step_quantity_readers(
                    &mut action.effects,
                    &mut body.decisions,
                    &mut body.effects,
                    result.as_ref(),
                )
            })
            .map_err(|expected| program_failure(cursor.fail(expected)))?;
        // `you may pay X life, where X is its power. If you do, draw X
        // cards.`: the body's X is the one its producer sentence defined
        // (CR 107.3), recorded once before the payment.
        resolve_producer_where_x_readers(&action.effects, &mut body.effects);
        // `You may copy the exiled card. If you do, you may cast the copy`:
        // the body casts the copies its producer created (CR 707.12).
        cursor.enter("lower.program.outcome.card-copies");
        cursor
            .require(
                !scope.holds_uncast_card_copies(),
                "an outcome body that casts the card copies its producer created",
            )
            .map_err(&program_failure)?;
        let after_body = scope.clone();
        let mut after_otherwise = None;
        let otherwise = match otherwise {
            Some(otherwise) => {
                // The complementary sentence resolves exactly when the body
                // does not: after the performed instruction for `If you
                // don't, A. Otherwise, B.`, else without it. It names the
                // producer's player targets, not the body's.
                match outcome {
                    PerformanceOutcome::Declined => scope.restore_scope(&produced),
                    PerformanceOutcome::Performed | PerformanceOutcome::Reflexive => {
                        scope.restore_scope(unperformed)
                    }
                }
                scope.set_inherited_player_targets(producer_players.clone());
                let lowered = lower_with(cursor, otherwise.inner_sequence(), scope)?;
                after_otherwise = Some(scope.clone());
                // A declined branch written as its own permission keeps its
                // optional wrapper (`Otherwise, you may ...`), and one written
                // as an optional cost keeps its cost block (`Otherwise, you
                // may pay {1}. If you do, ...`).
                Some(match otherwise.as_ref() {
                    EffectProgramNode::Optional { .. }
                    | EffectProgramNode::Outcome {
                        producer: OutcomeProducer::Cost(_),
                        ..
                    } => wrap_lowered_effect_program(cursor, otherwise, lowered)
                        .map_err(&program_failure)?,
                    _ => lowered,
                })
            }
            None => None,
        };
        // A later sentence reads only the antecedents every path of the
        // block leaves unchanged; an observation made or narrowed on one
        // path only never escapes the block (CR 608.2c).
        let mut paths = vec![&produced, &after_body];
        paths.extend(after_otherwise.as_ref());
        scope.continue_after_paths(&before, &paths);
        // `At the beginning of the next end step, you may pay {2}. If you
        // don't, ...`: the outcome observes the delayed instruction, so the
        // whole block is the created trigger's (CR 603.7, 608.2c).
        let delayed =
            super::outcome_delayed_step_frame(producer).map(|first_effect| DelayedOutcome {
                first_effect,
                inherited_bindings: before.allocated_binding_ids(),
            });
        return lower_action_outcome(
            cursor,
            permission.as_ref(),
            *producer_scope,
            result.as_ref(),
            action,
            *outcome,
            body,
            otherwise,
            delayed,
        )
        .and_then(|mut lowered| {
            if *result_each_object {
                cursor.enter("lower.program.reflexive-result.each-object");
                repeat_reflexive_per_object(&mut lowered.effects)
                    .map_err(|expected| cursor.fail(expected))?;
            }
            Ok(lowered)
        })
        .and_then(|lowered| install_reflexive_guard(cursor, guard.as_ref(), lowered))
        .map_err(program_failure);
    }
    // An independent sentence group (an offer, coordinated alternatives)
    // keeps its own isolated scope; it publishes no observation.
    let mut lower_isolated = |cursor: &mut OracleTokenCursor<'_>, sequence: &EffectSequenceNode| {
        let mut collections = CardCollectionMemory::default();
        let lowered = lower_with(cursor, sequence, &mut collections)?;
        // A card copy exists only to be cast (CR 707.12): a sentence whose
        // copies no cast consumes, and no `If you do` body casts, is refused.
        if collections.holds_uncast_card_copies() {
            cursor.enter("lower.program.card-copies.uncast");
            return Err(program_failure(cursor.fail(
                "an instruction casting the card copies this sentence created",
            )));
        }
        Ok(lowered)
    };
    if let EffectProgramNode::Offer {
        players,
        excluding_controller,
        producer,
        performed,
        declined,
    } = step
    {
        let action = lower_isolated(cursor, producer)?;
        let performed = match performed {
            Some(body) => Some(lower_isolated(cursor, body)?),
            None => None,
        };
        let declined = match declined {
            Some(body) => Some(lower_isolated(cursor, body)?),
            None => None,
        };
        return lower_offered_action(
            cursor,
            *players,
            *excluding_controller,
            action,
            [performed, declined],
        )
        .map_err(program_failure);
    }
    if let EffectProgramNode::Alternatives { player, options } = step {
        let mut lowered = Vec::with_capacity(options.len());
        for (label, sequence) in options {
            lowered.push((*label, lower_isolated(cursor, sequence)?));
        }
        return lower_alternatives(cursor, player, lowered).map_err(program_failure);
    }
    if let EffectProgramNode::CreatedReplacement { replacement, .. } = step {
        return lower_created_replacement_step(cursor, replacement).map_err(program_failure);
    }
    // `FACING faces a villainous choice — OPTION, or OPTION.`: two isolated
    // programs, one chosen by the facing player (the frame reads no cards).
    if let EffectProgramNode::ChoiceProcedure(frame) = step
        && let ChoiceProcedureNode::Villainous(choice) = frame.as_ref()
    {
        return lower_villainous_choice(cursor, choice, &mut lower_isolated, &program_failure);
    }
    // Every other sentence reads the program's lexical scope.
    let mut lower = |cursor: &mut OracleTokenCursor<'_>,
                     sequence: &EffectSequenceNode,
                     scope: &mut CardCollectionMemory| {
        let lowered = lower_with(cursor, sequence, scope)?;
        // A card copy exists only to be cast (CR 707.12): a sentence whose
        // copies no cast consumes, and no `If you do` body casts, is refused.
        if scope.holds_uncast_card_copies() {
            cursor.enter("lower.program.card-copies.uncast");
            return Err(program_failure(cursor.fail(
                "an instruction casting the card copies this sentence created",
            )));
        }
        Ok(lowered)
    };
    // `As many times as you choose, you may ACTION. ...` (CR 608.2d): the
    // sequence is lowered once, its first action the repeated instruction;
    // the later actions read what every performance observed.
    if let EffectProgramNode::ChosenRepetition { body } = step {
        scope.set_continuation_reads_cards(later_reads_cards);
        scope.set_repeated_observations(true);
        let lowered = lower(cursor, body.inner_sequence(), scope);
        scope.set_repeated_observations(false);
        scope.set_continuation_reads_cards(false);
        let lowered =
            wrap_lowered_effect_program(cursor, body, lowered?).map_err(&program_failure)?;
        return lower_chosen_repetition(cursor, lowered).map_err(program_failure);
    }
    // `PRODUCER. ACTOR separates those cards into two piles. ...`: the
    // producer reads the program's scope, and the procedure consumes the
    // cards it observed.
    if let EffectProgramNode::ChoiceProcedure(frame) = step
        && let ChoiceProcedureNode::Piles(piles) = frame.as_ref()
    {
        return lower_pile_procedure(cursor, piles, scope, &mut lower, &program_failure);
    }
    if let EffectProgramNode::Outcome {
        permission,
        producer: OutcomeProducer::Cost(cost),
        outcome,
        body,
        otherwise: Some(otherwise),
        ..
    } = step
    {
        // The cost reads no cards; the body and its complement each read
        // the antecedents before the block, and only what both leave
        // unchanged continues.
        let before = scope.clone();
        let body = lower(cursor, body.inner_sequence(), scope)?;
        let after_body = scope.clone();
        scope.restore_scope(&before);
        let lowered_otherwise = lower(cursor, otherwise.inner_sequence(), scope)?;
        let after_otherwise = scope.clone();
        scope.continue_after_paths(&before, &[&after_body, &after_otherwise]);
        // The declined branch keeps its own permission or cost block.
        let otherwise = match otherwise.as_ref() {
            EffectProgramNode::Optional { .. }
            | EffectProgramNode::Outcome {
                producer: OutcomeProducer::Cost(_),
                ..
            } => wrap_lowered_effect_program(cursor, otherwise, lowered_otherwise)
                .map_err(&program_failure)?,
            _ => lowered_otherwise,
        };
        return lower_optional_cost_outcome(
            cursor,
            permission.as_ref(),
            cost,
            *outcome,
            body,
            Some(otherwise),
        )
        .map_err(program_failure);
    }
    // A sentence wrapped in a permission or a resolution cost (`You may
    // ...`, `You may pay {1}. If you do, ...`) runs only on one path: what
    // it observes or narrows does not escape to the later sentences. A plain
    // sentence's last observing action records what it observed when the
    // next sentence reads it.
    // `you may pay {E}{E}. When you do, choose one — ...`: a modal reflexive
    // body has no written sequence; the wrapper lowers its modes.
    if let EffectProgramNode::Outcome {
        producer: OutcomeProducer::Cost(_),
        body,
        ..
    } = step
        && matches!(body.as_ref(), EffectProgramNode::Modal { .. })
    {
        let empty = LoweredEffectSequence {
            decisions: Vec::new(),
            effects: Vec::new(),
        };
        return wrap_lowered_effect_program(cursor, step, empty).map_err(program_failure);
    }
    let before = scope.clone();
    // A turn-order frame orders its own sentence's procedure only; the
    // sentence runs on every path like a plain one.
    let wrapped = !matches!(
        step,
        EffectProgramNode::Sequence(_) | EffectProgramNode::TurnOrder { .. }
    );
    scope.set_continuation_reads_cards(!wrapped && later_reads_cards);
    let lowered = lower(cursor, step.inner_sequence(), scope);
    scope.set_continuation_reads_cards(false);
    let lowered = lowered?;
    if wrapped {
        let after = scope.clone();
        scope.continue_after_paths(&before, &[&after]);
    }
    wrap_lowered_effect_program(cursor, step, lowered).map_err(program_failure)
}

/// The instruction an outcome observes (CR 608.2c, 603.12): one measured
/// primitive (`action`) or an instruction group (`actions`): the shared
/// effect sequence of the producing sentence, whose choices and actions the
/// runtime measures together (`reveal a Dinosaur card from your hand`,
/// `exile two cards from your graveyard`, `discard your hand and draw two
/// cards`).
#[derive(Clone, Debug)]
enum MeasuredInstruction {
    Single(Value),
    Group(Vec<Value>),
}

impl MeasuredInstruction {
    fn effects(&self) -> &[Value] {
        match self {
            Self::Single(instruction) => std::slice::from_ref(instruction),
            Self::Group(members) => members,
        }
    }

    /// Installs the instruction on its outcome effect.
    fn install(self, effect: &mut Value) {
        match self {
            Self::Single(instruction) => effect["action"] = instruction,
            Self::Group(members) => effect["actions"] = Value::Array(members),
        }
    }
}

/// The role one lowered member plays in a measured instruction group; the
/// contract mirrors the runtime's `measured_group_supported`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupMemberRole {
    /// A choice a later member acts on (`chooseCards`, `choosePermanents`):
    /// it must choose the number the instruction asks for.
    Selection,
    /// A bound value or an always-performed bookkeeping step.
    Neutral,
    /// An action whose performance the runtime measures.
    Measured,
    /// A value chosen from a nonempty domain (`you may choose a card type.
    /// If you do, ...`): performed whenever the optional instruction is.
    ValueChoice,
}

fn group_member_role(member: &Value) -> Option<GroupMemberRole> {
    match member["kind"].as_str() {
        Some("chooseCards" | "choosePermanents") if member["id"].is_string() => {
            Some(GroupMemberRole::Selection)
        }
        Some(
            "chooseOption" | "chooseCreatureType" | "chooseColor" | "chooseCardName"
            | "chooseBasicLandType"
            // The amount of a later payment (`pay any amount of life`, CR
            // 107.1c): chosen from its bounded range, the payment measured.
            | "chooseNumber",
        ) if member["id"].is_string() => Some(GroupMemberRole::ValueChoice),
        Some("bind") if member["id"].is_string() => Some(GroupMemberRole::Neutral),
        // The order of cards a later member moves into a library (CR 401.4):
        // always performed, its decision is read by the measured move.
        Some("chooseOrder") if member["id"].is_string() => Some(GroupMemberRole::Neutral),
        Some("shuffleZone" | "shuffleLibrariesHolding" | "recordLibrarySearch") => {
            Some(GroupMemberRole::Neutral)
        }
        Some("revealCards") => member["cards"]
            .is_object()
            .then_some(GroupMemberRole::Measured),
        Some("discardCards") if member.get("cards").is_some() => member["cards"]
            .is_object()
            .then_some(GroupMemberRole::Measured),
        Some("sacrificePermanents") if member.get("objects").is_some() => member["objects"]
            .is_object()
            .then_some(GroupMemberRole::Measured),
        _ => optional_action_measured(member).then_some(GroupMemberRole::Measured),
    }
}

/// The measured instruction of a lowered producing sentence: one measured
/// primitive, a disjunction of measured groups, or a group of members that
/// all have a role and at least one measured action. `None` otherwise.
fn measured_instruction_of(effects: &[Value]) -> Option<MeasuredInstruction> {
    if let [instruction] = effects
        && (optional_action_measured(instruction) || measured_disjunction(instruction))
    {
        return Some(MeasuredInstruction::Single(instruction.clone()));
    }
    // A keyword action that publishes its completion signal (`it connives`,
    // `earthbend 2`): the signal is its performance (CR 701.50f), whatever
    // its own steps did. The runtime mirrors this in
    // `signalled_keyword_group_supported`.
    if signalled_keyword_group(effects) {
        return Some(MeasuredInstruction::Group(effects.to_vec()));
    }
    let roles = effects
        .iter()
        .map(group_member_role)
        .collect::<Option<Vec<_>>>()?;
    // A selection is measured too: `you may choose a card from it. If you
    // do, ...` is performed when the requested cards were chosen.
    roles
        .iter()
        .any(|role| {
            matches!(
                role,
                GroupMemberRole::Measured
                    | GroupMemberRole::Selection
                    | GroupMemberRole::ValueChoice
            )
        })
        .then(|| MeasuredInstruction::Group(effects.to_vec()))
}

/// A group whose last member is the completion signal of the keyword action
/// the other members spell out.
pub(in crate::oracle::canonical) fn signalled_keyword_group(effects: &[Value]) -> bool {
    match effects.split_last() {
        Some((signal, steps)) => {
            !steps.is_empty()
                && signal["kind"] == "emitAbilitySignal"
                && signal["abilityId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
                && steps
                    .iter()
                    .all(|step| step["kind"].is_string() && step["kind"] != "emitAbilitySignal")
        }
        None => false,
    }
}

/// `sacrifice an artifact or discard a card` (`chooseOneEffect`): the
/// performer chooses one option; each option is its own measured group.
fn measured_disjunction(instruction: &Value) -> bool {
    instruction["kind"] == "chooseOneEffect"
        && instruction["options"].as_array().is_some_and(|options| {
            options.len() >= 2
                && options.iter().all(|option| {
                    option["effects"]
                        .as_array()
                        .is_some_and(|effects| measured_instruction_of(effects).is_some())
                })
        })
}

/// The instruction an outcome observes, validated against its body: the
/// runtime must measure its performance, the body must be nonempty, and the
/// two independently lowered sentences must not shadow each other's results.
fn measured_outcome_instruction(
    cursor: &mut OracleTokenCursor<'_>,
    action: &[Value],
    body: &LoweredEffectSequence,
    role: OutcomeInstructionRole,
) -> MachineResult<MeasuredInstruction> {
    let (count, measured, effects, names) = match role {
        OutcomeInstructionRole::Optional => (
            "an optional instruction",
            "an optional instruction whose performance the runtime measures",
            "a nonempty optional-action outcome program",
            "distinct local results across the optional action and its outcome",
        ),
        OutcomeInstructionRole::Mandatory => (
            "an outcome-producing instruction",
            "an instruction whose performance the runtime measures",
            "a nonempty outcome program",
            "distinct local results across the instruction and its outcome",
        ),
    };
    cursor.require(!action.is_empty(), count)?;
    let Some(instruction) = measured_instruction_of(action) else {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::MeasuredPerformance,
            measured,
        ));
    };
    cursor.enter(match role {
        OutcomeInstructionRole::Optional => "lower.program.optional-action.effects",
        OutcomeInstructionRole::Mandatory => "lower.program.reflexive-action.effects",
    });
    cursor.require(!body.effects.is_empty(), effects)?;
    let instruction_names = instruction
        .effects()
        .iter()
        .flat_map(local_result_names)
        .collect::<std::collections::BTreeSet<_>>();
    cursor.require(
        body.effects
            .iter()
            .all(|effect| local_result_names(effect).is_disjoint(&instruction_names)),
        names,
    )?;
    Ok(instruction)
}

/// `optionalEffects{chooseOneEffect}`: the performer may perform one of the
/// coordinated actions. Each option was lowered from the same written object,
/// so their declarations must be the same one declaration.
fn lower_alternatives(
    cursor: &mut OracleTokenCursor<'_>,
    player: &LocalPlayerReference,
    options: Vec<(&'static str, LoweredEffectSequence)>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.alternatives.actor");
    let player = lower_optional_program_player(cursor, player)?;
    cursor.enter("lower.program.alternatives.effects");
    cursor.require(
        options.len() >= 2 && options.iter().all(|(_, option)| !option.effects.is_empty()),
        "two nonempty coordinated alternatives",
    )?;
    cursor.enter("lower.program.alternatives.declarations");
    let decisions = options[0].1.decisions.clone();
    cursor.require(
        options
            .iter()
            .all(|(_, option)| option.decisions == decisions),
        "one declaration of the object every alternative acts on",
    )?;
    let options = options
        .into_iter()
        .map(|(label, option)| json!({ "label": label, "effects": option.effects }))
        .collect::<Vec<_>>();
    Ok(LoweredEffectSequence {
        decisions,
        effects: vec![json!({
            "kind": "optionalEffects",
            "player": player.clone(),
            "effects": [{
                "kind": "chooseOneEffect",
                "player": player,
                "options": options,
            }],
        })],
    })
}

#[derive(Clone, Copy)]
enum OutcomeInstructionRole {
    Optional,
    Mandatory,
}

/// An instruction producer and its outcome body. With a permission the
/// performer chooses (`optionalAction`); without one the mandatory
/// instruction runs and its measured performance gates the body
/// (`performAction`). A producer that extends over earlier sentences (whose
/// antecedents its own sentence reads) runs them first, unmeasured: the
/// outcome observes only its final instruction.
/// The delayed step trigger an outcome block belongs to: the frame's first
/// action names its captures, and the bindings of earlier sentences are the
/// results the trigger may read.
struct DelayedOutcome {
    first_effect: usize,
    inherited_bindings: std::collections::BTreeSet<String>,
}

#[allow(clippy::too_many_arguments)]
fn lower_action_outcome(
    cursor: &mut OracleTokenCursor<'_>,
    permission: Option<&LocalPlayerReference>,
    scope: ProducerScope,
    result: Option<&ReflexiveResultNode>,
    action: LoweredEffectSequence,
    outcome: PerformanceOutcome,
    body: LoweredEffectSequence,
    otherwise: Option<LoweredEffectSequence>,
    delayed: Option<DelayedOutcome>,
) -> MachineResult<LoweredEffectSequence> {
    let LoweredEffectSequence {
        decisions: mut declarations,
        mut effects,
    } = action;
    let prefix = match scope {
        ProducerScope::Sentence => Vec::new(),
        // `EXILE. PERMIT. When you exile a nonland card this way, ...`: the
        // reflexive event names its producing action by the restated verb
        // (CR 603.12), so the whole instruction runs as written and the
        // event reads the latest action of that verb, whichever sentence.
        ProducerScope::FinalInstruction if result.is_some() => Vec::new(),
        ProducerScope::FinalInstruction => {
            cursor.enter("lower.program.outcome.final-instruction");
            // Only a node that wraps its whole sentence (a sentence condition,
            // the sentence's own permission, or the delayed trigger its
            // timing creates) is known to be that sentence's instruction; any
            // other final effect may be one of several actions of the final
            // sentence.
            let last = effects
                .pop()
                .filter(|last| {
                    matches!(
                        last["kind"].as_str(),
                        Some("conditional" | "optionalEffects")
                    ) || (delayed.is_some() && last["kind"] == "installDelayedStepTrigger")
                })
                .ok_or_else(|| {
                    cursor
                        .fail("a final conditional or permission instruction the outcome observes")
                })?;
            std::mem::replace(&mut effects, vec![last])
        }
    };
    let player = match permission {
        Some(player) => {
            cursor.enter("lower.program.optional-action.actor");
            Some(lower_optional_program_player(cursor, player)?)
        }
        None => None,
    };
    // The delayed trigger's own actions are the instruction the outcome
    // observes; the lowered block then replaces them inside the trigger.
    let delayed = match delayed {
        Some(delayed) => {
            cursor.enter("lower.program.outcome.delayed-instruction");
            let [install] = effects.as_slice() else {
                return Err(
                    cursor.fail("one delayed step trigger whose instruction the outcome observes")
                );
            };
            let install = install.clone();
            effects = install["effects"]
                .as_array()
                .cloned()
                .ok_or_else(|| cursor.fail("the delayed trigger's lowered instruction"))?;
            Some((install, delayed))
        }
        None => None,
    };
    let optional = player.is_some();
    let mut lowered = lower_gated_outcome(
        cursor,
        player,
        effects,
        result,
        outcome,
        body,
        otherwise,
        &declarations,
    )?;
    if let Some((mut install, delayed)) = delayed {
        super::extend_delayed_step_trigger(
            cursor,
            &mut install,
            std::mem::take(&mut lowered.effects),
            delayed.first_effect,
            &prefix,
            &delayed.inherited_bindings,
        )?;
        lowered.effects = vec![install];
    }
    declarations.extend(lowered.decisions);
    cursor.enter(if optional {
        "lower.program.optional-action.declarations"
    } else {
        "lower.program.reflexive-action.declarations"
    });
    require_distinct_declarations(
        cursor,
        &declarations,
        "distinct declaration ids across the instruction and its outcome",
    )?;
    let mut program = prefix;
    program.extend(lowered.effects);
    Ok(LoweredEffectSequence {
        decisions: declarations,
        effects: program,
    })
}

/// The producer's lowered instruction and the outcome it gates. A producing
/// sentence gated by its own condition (`If it's a land card, you may put it
/// onto the battlefield.`, `Then if you control four or more Treasures,
/// sacrifice this Saga.`) performs nothing when the condition is false, so
/// that branch runs the declined outcome (CR 608.2c). A permission written
/// inside the producing sentence (`If COND, you may ACTION.`) is the
/// optional instruction's own.
#[allow(clippy::too_many_arguments)]
fn lower_gated_outcome(
    cursor: &mut OracleTokenCursor<'_>,
    player: Option<Value>,
    effects: Vec<Value>,
    result: Option<&ReflexiveResultNode>,
    outcome: PerformanceOutcome,
    body: LoweredEffectSequence,
    otherwise: Option<LoweredEffectSequence>,
    declarations: &[Value],
) -> MachineResult<LoweredEffectSequence> {
    if player.is_none()
        && let [gate] = effects.as_slice()
        && gate["kind"] == "conditional"
        && gate["else"].as_array().is_some_and(Vec::is_empty)
        && let Some(then) = gate["then"].as_array().filter(|then| !then.is_empty())
    {
        cursor.enter("lower.program.outcome.gated-producer");
        let when_false = match outcome {
            PerformanceOutcome::Declined => Some(body.effects.clone()),
            PerformanceOutcome::Performed | PerformanceOutcome::Reflexive => otherwise
                .as_ref()
                .map(|otherwise| otherwise.effects.clone()),
        };
        let mut gate = gate.clone();
        let inner = lower_gated_outcome(
            cursor,
            None,
            then.clone(),
            result,
            outcome,
            body,
            otherwise,
            declarations,
        )?;
        gate["then"] = Value::Array(inner.effects);
        gate["else"] = Value::Array(when_false.unwrap_or_default());
        return Ok(LoweredEffectSequence {
            decisions: inner.decisions,
            effects: vec![gate],
        });
    }
    // `ACTION, then you may VERB. When you VERB ... this way, BODY.` / `When
    // you do, BODY.` (CR 603.12, 608.2c): the permission that closes the
    // producing sentence is the instruction the outcome restates; the
    // mandatory actions before it run unmeasured. A reflexive event whose
    // verb the permission does not perform keeps reading the whole sentence.
    if player.is_none()
        && let Some((last, prefix)) = effects.split_last()
        && !prefix.is_empty()
        && single_decider_permission(last).is_some_and(|inner| {
            result.is_none_or(|result| {
                inner
                    .iter()
                    .any(|member| result.verb.records_result(member))
            })
        })
        && !prefix
            .iter()
            .any(|member| single_decider_permission(member).is_some())
    {
        cursor.enter("lower.program.outcome.closing-permission");
        let prefix = prefix.to_vec();
        let lowered = lower_gated_outcome(
            cursor,
            None,
            vec![last.clone()],
            result,
            outcome,
            body,
            otherwise,
            declarations,
        )?;
        let mut program = prefix;
        program.extend(lowered.effects);
        return Ok(LoweredEffectSequence {
            decisions: lowered.decisions,
            effects: program,
        });
    }
    // One player decides; a population's permission (`each opponent may`)
    // has no single outcome and stays a measured-performance failure.
    if player.is_none()
        && let [optional] = effects.as_slice()
        && optional["kind"] == "optionalEffects"
        && optional.get("revealSource").is_none()
        && optional["player"].is_object()
        && !matches!(
            optional["player"]["kind"].as_str(),
            Some("opponentsOf" | "eachPlayer" | "chosenTargets" | "eachOpponent")
        )
        && let Some(inner) = optional["effects"].as_array()
    {
        cursor.enter("lower.program.outcome.inner-permission");
        if let Some(result) = result {
            return lower_reflexive_result(
                cursor,
                Some(optional["player"].clone()),
                inner.clone(),
                result,
                body,
                declarations,
            );
        }
        // Another player's permission (`defending player may pay {U}. If
        // that player does, ...`): the performer decides and performs. Its
        // instruction was read in the performer's person, so the controller
        // it names is the performer (CR 608.2c, 608.2d); the outcomes stay
        // the ability controller's instructions.
        let (player, inner) = match optional.get("performer") {
            Some(performer) => (
                performer.clone(),
                inner
                    .iter()
                    .map(|effect| performer_as_controller(effect, performer))
                    .collect(),
            ),
            None => (optional["player"].clone(), inner.clone()),
        };
        return lower_optional_action(cursor, player, inner, outcome, body, otherwise);
    }
    if let Some(result) = result {
        return lower_reflexive_result(cursor, player, effects, result, body, declarations);
    }
    // `Pay {3}{U}{U}. If you don't, ...` (CR 118.12): the controller is
    // never forced to pay mana, so the written payment instruction is the
    // offer `you may pay {3}{U}{U}` the outcome observes, the same optional
    // resolution cost as its permission form.
    if player.is_none()
        && outcome != PerformanceOutcome::Reflexive
        && declinable_mana_payment(&effects)
    {
        cursor.enter("lower.program.outcome.declinable-payment");
        return lower_optional_action(cursor, controller(), effects, outcome, body, otherwise);
    }
    match player {
        Some(player) => lower_optional_action(cursor, player, effects, outcome, body, otherwise),
        None => lower_performed_action(cursor, effects, outcome, body, otherwise),
    }
}

/// The controller's payment of a fixed mana cost (`pay {3}{U}{U}`), the one
/// instruction a player may always decline by not activating mana
/// abilities (CR 118.12, 605.3a).
fn declinable_mana_payment(effects: &[Value]) -> bool {
    matches!(
        effects,
        [payment] if payment["kind"] == "payCost"
            && payment["player"] == controller()
            && payment["cost"]["kind"] == "payMana"
            && payment["cost"]["manaCost"].is_string()
            && payment["cost"].get("genericAmount").is_none()
    )
}

/// `effect` with every reference to the ability controller replaced by the
/// performer whose person the instruction was read in.
fn performer_as_controller(effect: &Value, performer: &Value) -> Value {
    if *effect == controller() {
        return performer.clone();
    }
    match effect {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| performer_as_controller(item, performer))
                .collect(),
        ),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), performer_as_controller(value, performer)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `INSTRUCTION. When you VERB [one or more] NOUN this way, BODY.` (CR
/// 603.12): the instruction runs as written (it is not gated on its own
/// performance), the action of the restated verb records the objects it
/// affected, and a reflexive ability is created when at least one of them
/// satisfies the noun. The reflexive ability declares its own targets when
/// it is put on the stack. With a permission, the whole block is the
/// performer's optional instruction.
fn lower_reflexive_result(
    cursor: &mut OracleTokenCursor<'_>,
    player: Option<Value>,
    mut effects: Vec<Value>,
    result: &ReflexiveResultNode,
    body: LoweredEffectSequence,
    declarations: &[Value],
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.reflexive-result.producer");
    // The nearest action of the instruction that runs the restated verb.
    let position = effects
        .iter()
        .rposition(|member| result.verb.records_result(member))
        .ok_or_else(|| {
            cursor.fail("an action of the instruction that the reflexive event restates")
        })?;
    cursor.require(
        result.one_or_more
            || affects_one_object(&effects[position])
            || moves_one_declared_target(declarations, &effects[position])
            || moves_one_bound_library_top_card(&effects[..position], &effects[position])
            || moves_one_chosen_card(&effects[..position], &effects[position]),
        "a single affected object for a singular reflexive event (`a`/`an`), or `one or more`",
    )?;
    let objects = action_result_objects(&mut effects[position], position)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.enter("lower.program.reflexive-result.objects");
    let restated = if result.predicate == ObjectPredicate::ObjectKind(ObjectKind::Card) {
        objects
    } else if result.verb.preserves_card_characteristics()
        && result.predicate.is_in_domain(ObjectKind::Card)
    {
        json!({
            "kind": "filterObjects",
            "objects": objects,
            "where": lower_card_object_predicate(&result.predicate),
        })
    } else if result.verb == ActionResultVerb::PutOntoBattlefield
        && let Some(filter) = Some(lower_permanent_object_predicate(&result.predicate))
            .filter(|filter| !filter.is_null())
    {
        // `When an Equipment enters this way`: the cards the move put onto
        // the battlefield are the permanents they became (CR 110.2), read
        // with the permanent noun (`reflexive_event.rs`).
        json!({ "kind": "filterObjects", "objects": objects, "where": filter })
    } else {
        return Err(cursor.fail("a restated card noun the affected cards keep readable"));
    };
    cursor.enter("lower.program.reflexive-result.body");
    cursor.require(!body.effects.is_empty(), "a nonempty reflexive ability")?;
    let producer_names = effects
        .iter()
        .flat_map(local_result_names)
        .collect::<std::collections::BTreeSet<_>>();
    cursor.require(
        body.effects
            .iter()
            .all(|effect| local_result_names(effect).is_disjoint(&producer_names)),
        "distinct local results across the instruction and its reflexive ability",
    )?;
    let reflexive = reflexive_trigger(&player.clone().unwrap_or_else(controller), body);
    effects.push(json!({
        "kind": "conditional",
        "condition": {
            "kind": "compare",
            "left": { "kind": "countObjects", "objects": restated },
            "operator": ">=",
            "right": { "kind": "integer", "value": 1 },
        },
        "then": [reflexive],
        "else": [],
    }));
    let effects = match player {
        Some(player) => vec![json!({
            "kind": "optionalEffects",
            "player": player,
            "effects": effects,
        })],
        None => effects,
    };
    Ok(LoweredEffectSequence {
        decisions: Vec::new(),
        effects,
    })
}

/// The inner instructions of one player's permission (`you may VERB`), the
/// only optional instruction with a single performance an outcome observes.
/// A population's permission (`each opponent may`) has none.
fn single_decider_permission(effect: &Value) -> Option<&Vec<Value>> {
    (effect["kind"] == "optionalEffects"
        && effect.get("revealSource").is_none()
        && effect.get("onDeclined").is_none()
        && effect["player"].is_object()
        && !matches!(
            effect["player"]["kind"].as_str(),
            Some("opponentsOf" | "eachPlayer" | "chosenTargets" | "eachOpponent")
        ))
    .then(|| effect["effects"].as_array())
    .flatten()
}

/// True when the action affects at most one object: a literal count of one,
/// or one declared target.
fn affects_one_object(member: &Value) -> bool {
    let one = json!({ "kind": "integer", "value": 1 });
    match member["kind"].as_str() {
        Some("discardCards" | "mill" | "sacrificePermanents") => {
            member.get("cards").is_none()
                && member.get("objects").is_none()
                && member["count"] == one
        }
        Some("sacrificePermanent" | "destroyPermanent") => member["permanent"].is_object(),
        Some("revealCards" | "exileTargetCards" | "moveCards") => {
            member["cards"]["kind"] == "chosenTarget"
        }
        _ => false,
    }
}

/// True when `member` moves or exiles the cards of one target declaration
/// of the instruction that declares at most one target (`exile target card
/// from a graveyard`): at most one card moves (CR 115.1, 603.12).
fn moves_one_declared_target(declarations: &[Value], member: &Value) -> bool {
    let one = |bound: &Value| bound.as_u64() == Some(1) || bound["value"].as_u64() == Some(1);
    matches!(
        member["kind"].as_str(),
        Some("exileTargetCards" | "moveCards")
    ) && member["cards"]["kind"] == "chosenTargets"
        && declarations.iter().any(|declaration| {
            declaration["kind"] == "chooseTargets"
                && declaration["id"] == member["cards"]["id"]
                && one(&declaration["maximum"])
        })
}

/// True when `member` moves the cards an earlier `bind` of `before` fixed
/// as the top card of one player's library (`exile the top card of your
/// library`): a literal count of one from one library is at most one card.
fn moves_one_bound_library_top_card(before: &[Value], member: &Value) -> bool {
    if member["kind"] != "moveCards" || member["cards"]["kind"] != "boundObjects" {
        return false;
    }
    let Some(binding) = member["cards"]["binding"].as_str() else {
        return false;
    };
    before.iter().rev().any(|effect| {
        effect["kind"] == "bind"
            && effect["id"].as_str() == Some(binding)
            && effect["value"]["kind"] == "libraryTopCards"
            && effect["value"]["zone"]["player"].is_object()
            && effect["value"]["count"] == json!({ "kind": "integer", "value": 1 })
    })
}

/// True when `member` moves to the battlefield the cards one earlier choice
/// of `before` decided, and that choice picks at most one card (`put a land
/// card from your hand onto the battlefield`: a count of one, or the lesser
/// of one and the candidates), or one conjured card: at most one permanent
/// enters, so a singular reflexive event is unambiguous (CR 603.12).
fn moves_one_chosen_card(before: &[Value], member: &Value) -> bool {
    if member["kind"] != "moveCards" || member["cards"]["kind"] != "decisionResult" {
        return false;
    }
    // `decisionResult` names its decision by `decisionId` (older lowerings
    // by `id`).
    let Some(id) = member["cards"]["decisionId"]
        .as_str()
        .or_else(|| member["cards"]["id"].as_str())
    else {
        return false;
    };
    let one = json!({ "kind": "integer", "value": 1 });
    let at_most_one = |count: &Value| {
        *count == one
            || (count["kind"] == "minimum"
                && count["operands"]
                    .as_array()
                    .is_some_and(|values| values.contains(&one)))
    };
    before.iter().rev().any(|effect| {
        matches!(
            effect["kind"].as_str(),
            Some("chooseCards" | "conjureCards")
        ) && effect["id"].as_str() == Some(id)
            // An exact count, or a bounded choice (`minimum`/`maximum`)
            // of at most one card.
            && (at_most_one(&effect["count"]) || at_most_one(&effect["maximum"]))
    })
}

/// `Whenever EVENT this way, BODY.` (CR 603.2c, 603.12): the one reflexive
/// creation a reflexive result lowered (created when at least one restated
/// object exists) is repeated once for each restated object instead. A
/// lowering with no such creation, or several, fails explicitly.
fn repeat_reflexive_per_object(effects: &mut [Value]) -> Result<(), &'static str> {
    fn visit(effects: &mut [Value], rewritten: &mut usize) {
        for effect in effects.iter_mut() {
            let restated = (effect["kind"] == "conditional"
                && effect["condition"]["kind"] == "compare"
                && effect["condition"]["operator"] == ">="
                && effect["condition"]["right"] == json!({ "kind": "integer", "value": 1 })
                && effect["condition"]["left"]["kind"] == "countObjects"
                && effect["else"].as_array().is_some_and(Vec::is_empty)
                && matches!(
                    effect["then"].as_array().map(Vec::as_slice),
                    Some([reflexive]) if reflexive["kind"] == "createReflexiveTrigger"
                ))
            .then(|| effect["condition"]["left"].clone());
            if let Some(count) = restated {
                let reflexive = effect["then"][0].take();
                *effect = json!({
                    "kind": "repeatEffects",
                    "count": count,
                    "effects": [reflexive],
                });
                *rewritten += 1;
                continue;
            }
            if effect["kind"] == "optionalEffects"
                && let Some(inner) = effect["effects"].as_array_mut()
            {
                visit(inner, rewritten);
            }
        }
    }
    let mut rewritten = 0;
    visit(effects, &mut rewritten);
    if rewritten == 1 {
        Ok(())
    } else {
        Err("one reflexive ability created for each object the instruction restates")
    }
}

/// The two complementary outcome programs in `onPerformed`/`onDeclined`
/// order: `body` resolves for `outcome`, `otherwise` for its complement.
fn complementary_effects(
    outcome: PerformanceOutcome,
    body: Vec<Value>,
    otherwise: Option<Vec<Value>>,
) -> (Vec<Value>, Option<Vec<Value>>) {
    match outcome {
        PerformanceOutcome::Declined => (otherwise.unwrap_or_default(), Some(body)),
        PerformanceOutcome::Performed | PerformanceOutcome::Reflexive => (body, otherwise),
    }
}

/// `performAction{action|actions, onPerformed, onDeclined}`: the mandatory
/// instruction runs, and its measured performance selects the outcome.
/// `If you do` keeps the body's declarations on the enclosing ability (CR
/// 608.2c); a reflexive ability declares its own targets when it is put on
/// the stack (CR 603.12). The returned declarations are the outcomes' own.
fn lower_performed_action(
    cursor: &mut OracleTokenCursor<'_>,
    action: Vec<Value>,
    outcome: PerformanceOutcome,
    body: LoweredEffectSequence,
    otherwise: Option<LoweredEffectSequence>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.reflexive-action.action");
    if let Some(payment) = unless_payment_result(&action) {
        return lower_unless_payment_outcome(cursor, action, payment, outcome, body, otherwise);
    }
    let instruction =
        measured_outcome_instruction(cursor, &action, &body, OutcomeInstructionRole::Mandatory)?;
    if let Some(otherwise) = otherwise.as_ref() {
        measured_outcome_instruction(
            cursor,
            &action,
            otherwise,
            OutcomeInstructionRole::Mandatory,
        )?;
    }
    let mut decisions = Vec::new();
    let (performed, declined) = match outcome {
        PerformanceOutcome::Performed | PerformanceOutcome::Declined => {
            decisions.extend(body.decisions);
            let otherwise = otherwise.map(|otherwise| {
                decisions.extend(otherwise.decisions);
                otherwise.effects
            });
            complementary_effects(outcome, body.effects, otherwise)
        }
        PerformanceOutcome::Reflexive => (vec![reflexive_trigger(&controller(), body)], None),
    };
    cursor.enter("lower.program.reflexive-action.declarations");
    require_distinct_declarations(
        cursor,
        &decisions,
        "distinct declaration ids across the instruction and its outcome",
    )?;
    let mut effect = json!({
        "kind": "performAction",
        "onPerformed": performed,
    });
    instruction.install(&mut effect);
    if let Some(declined) = declined {
        effect["onDeclined"] = Value::Array(declined);
    }
    Ok(LoweredEffectSequence {
        decisions,
        effects: vec![effect],
    })
}

/// The payment decision of an `unless` instruction (`counter target spell
/// unless its controller pays {2}`): the `tryPayCost` the unless frame built,
/// identified by its typed decision-id marker (not by the shape of the
/// lowered JSON), followed by the one conditional on that decision. `None`
/// for any other producing instruction.
fn unless_payment_result(action: &[Value]) -> Option<String> {
    let [payment, guarded] = action else {
        return None;
    };
    let id = payment["id"]
        .as_str()
        .filter(|id| is_unless_payment_decision(id))?;
    (payment["kind"] == "tryPayCost"
        && guarded["kind"] == "conditional"
        && guarded["condition"]["decisionId"].as_str() == Some(id))
    .then(|| id.to_string())
}

/// `If they do` / `If they don't` / `When they do` after an `unless`
/// payment (CR 608.2c, 603.12): the outcome observes the payment the
/// instruction offered, which the runtime records as the `costWasPaid`
/// result of that decision. The instruction runs unchanged; the outcome is
/// one conditional over the same recorded result.
fn lower_unless_payment_outcome(
    cursor: &mut OracleTokenCursor<'_>,
    mut action: Vec<Value>,
    payment: String,
    outcome: PerformanceOutcome,
    body: LoweredEffectSequence,
    otherwise: Option<LoweredEffectSequence>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.unless-outcome.effects");
    cursor.require(
        !body.effects.is_empty()
            && otherwise
                .as_ref()
                .is_none_or(|otherwise| !otherwise.effects.is_empty()),
        "a nonempty outcome of the `unless` payment",
    )?;
    let action_names = action
        .iter()
        .flat_map(local_result_names)
        .collect::<std::collections::BTreeSet<_>>();
    cursor.require(
        body.effects
            .iter()
            .chain(
                otherwise
                    .iter()
                    .flat_map(|otherwise| otherwise.effects.iter()),
            )
            .all(|effect| local_result_names(effect).is_disjoint(&action_names)),
        "distinct local results across the `unless` instruction and its outcome",
    )?;
    let mut decisions = Vec::new();
    let (paid, unpaid) = match outcome {
        PerformanceOutcome::Performed | PerformanceOutcome::Declined => {
            decisions.extend(body.decisions);
            let otherwise = otherwise.map(|otherwise| {
                decisions.extend(otherwise.decisions);
                otherwise.effects
            });
            complementary_effects(outcome, body.effects, otherwise)
        }
        PerformanceOutcome::Reflexive => (vec![reflexive_trigger(&controller(), body)], None),
    };
    cursor.enter("lower.program.unless-outcome.declarations");
    require_distinct_declarations(
        cursor,
        &decisions,
        "distinct declaration ids across the `unless` instruction and its outcome",
    )?;
    action.push(json!({
        "kind": "conditional",
        "condition": {
            "kind": "costWasPaid",
            "decisionId": payment,
            "value": true,
            "required": true,
        },
        "then": paid,
        "else": unpaid.unwrap_or_default(),
    }));
    Ok(LoweredEffectSequence {
        decisions,
        effects: action,
    })
}

fn require_distinct_declarations(
    cursor: &mut OracleTokenCursor<'_>,
    decisions: &[Value],
    expected: &str,
) -> MachineResult<()> {
    let mut ids = std::collections::BTreeSet::new();
    for decision in decisions {
        if let Some(id) = decision["id"].as_str() {
            cursor.require(ids.insert(id.to_string()), expected)?;
        }
    }
    Ok(())
}

/// Contract with the runtime's `optional_action_witness_supported`: the
/// primitive instructions whose actual performance the runtime measures for
/// `optionalAction` (one actor, one counted amount or referenced objects).
/// Another instruction stays an explicit failure, never `chosen = performed`.
fn optional_action_measured(instruction: &Value) -> bool {
    let single_player = |reference: &Value| {
        reference.is_object()
            && !matches!(
                reference["kind"].as_str(),
                Some("opponentsOf" | "eachPlayer" | "chosenTargets")
            )
    };
    match instruction["kind"].as_str() {
        Some("drawCards" | "mill" | "gainLife") => single_player(&instruction["player"]),
        Some("discardCards") => {
            single_player(&instruction["player"]) && instruction.get("cards").is_none()
        }
        // Every card held when the instruction began was discarded.
        Some("discardHand") => single_player(&instruction["player"]),
        // The full count left the player's graveyard (CR 701.13a).
        Some("exileCards") => single_player(&instruction["from"]["player"]),
        // At least the stated number of counters left the one object.
        Some("removeCounters") => {
            instruction["permanent"].is_object() && instruction["counter"].is_string()
        }
        Some("sacrificePermanents") => {
            single_player(&instruction["player"]) && instruction.get("objects").is_none()
        }
        Some("createTokens") => true,
        // The face-up source scheme was turned face down (CR 701.33a).
        Some("abandonScheme") => instruction["scheme"]["kind"] == "self",
        // A combat requirement applies to its creatures while they remain
        // on the battlefield (CR 508.1d, 509.1c), as a temporary
        // modification does.
        Some("installCombatRequirement") => instruction["creatures"].is_object(),
        // A library shuffle always happens, whatever it holds (CR 701.24d,
        // 701.24e): the shuffle event is its performance.
        Some("shuffleZone") => {
            instruction["zone"]["kind"] == "library"
                && single_player(&instruction["zone"]["player"])
                && instruction.get("excludeCards").is_none()
        }
        Some("putCounters") => matches!(
            instruction["permanent"]["kind"].as_str(),
            Some("self" | "abilitySource" | "chosenTarget")
        ),
        Some(
            "tapPermanent" | "untapPermanent" | "destroyPermanent" | "exilePermanent"
            | "sacrificePermanent",
        ) => instruction["permanent"].is_object(),
        Some("returnToOwnersHand") => instruction["object"].is_object(),
        Some("moveCards" | "exileTargetCards") => instruction["cards"].is_object(),
        // Some damage was dealt (CR 120.1); prevented damage is not.
        Some("dealDamage") => instruction["recipient"].is_object(),
        Some("loseLife") => single_player(&instruction["player"]),
        // The permanent is controlled by the new controller afterwards.
        Some("gainControlPermanent") => {
            instruction["permanent"].is_object() && instruction["controller"].is_object()
        }
        // The payer actually paid the resolution cost (`cost.rs`).
        Some("payCost") => single_player(&instruction["player"]) && instruction["cost"].is_object(),
        // The attachment became attached to the recipient (CR 701.3b).
        Some("attachPermanent") => {
            instruction["attachment"].is_object() && instruction["to"].is_object()
        }
        // The object was still the permanent the effect applied to.
        Some("modifyPowerToughness" | "grantKeyword") => instruction["object"].is_object(),
        // The card copy was created in exile (CR 707.12).
        Some("createCardCopy") => single_player(&instruction["player"]),
        // The object transformed (CR 701.27a); one that can't doesn't.
        Some("transformPermanent") => instruction["object"].is_object(),
        // The player got the counters (`you may get {E}{E}`, CR 122.1).
        Some("addPlayerCounters") => {
            single_player(&instruction["player"])
                && instruction["counter"].is_string()
                && instruction.get("count").is_some()
        }
        // The viewer looked at least one card (CR 701.16a has no card to
        // look at in an empty zone).
        Some("lookAtTopCards") => instruction["zone"]["kind"] == "library",
        Some("lookAtHand") => {
            single_player(&instruction["player"]) && single_player(&instruction["viewer"])
        }
        // The reveal found the requested number of matching cards.
        Some("revealFromTopUntilCount") => instruction["zone"]["kind"] == "library",
        // The object was still the permanent a characteristic change
        // applied to (CR 611.2c, 400.7).
        Some("addCardType" | "setBasePowerToughness" | "becomeCreature") => {
            instruction["object"].is_object()
        }
        // One offered cast: the player cast the spell (or played the land)
        // the instruction offered (CR 601.2i, 608.2c).
        Some("castAnyNumber") => {
            single_player(&instruction["player"]) && instruction["maximum"] == integer(1)
        }
        _ => false,
    }
}

/// `optionalAction{player, action, onPerformed, onDeclined}`. The action's
/// targets are declared by the enclosing ability; a reflexive outcome
/// declares its own when it is put on the stack (CR 603.12).
fn lower_optional_action(
    cursor: &mut OracleTokenCursor<'_>,
    player: Value,
    action: Vec<Value>,
    outcome: PerformanceOutcome,
    mut body: LoweredEffectSequence,
    mut otherwise: Option<LoweredEffectSequence>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.optional-action.action");
    // `you may choose a card type. If you do, ...`: the outcome reads the
    // type the optional instruction chose, rebound to that type's class.
    if let Some(Some(reader)) = super::resolution_type_choice::nested_type_choice(&action) {
        cursor.enter("lower.choose.type.consumer");
        for outcome in std::iter::once(&mut body).chain(otherwise.as_mut()) {
            super::resolution_type_choice::bind_chosen_type_readers(&mut outcome.effects, reader)
                .map_err(|expected| cursor.fail(expected))?;
        }
        cursor.enter("lower.program.optional-action.action");
    }
    // `you may pay {1}{G} if this permanent is attached to a creature you
    // control. If you do, ...` (CR 608.2c): the postposed condition gates
    // the offer itself. Where it fails the payment is never offered, so it
    // is not performed: the outcome of a declined payment applies.
    if let [gated] = action.as_slice()
        && gated["kind"] == "conditional"
        && gated["else"].as_array().is_none_or(Vec::is_empty)
        && let Some([payment]) = gated["then"].as_array().map(Vec::as_slice)
        && payment["kind"] == "payCost"
    {
        let condition = gated["condition"].clone();
        let declined_when_not_offered = match outcome {
            PerformanceOutcome::Performed | PerformanceOutcome::Reflexive => otherwise
                .as_ref()
                .map(|otherwise| otherwise.effects.clone()),
            PerformanceOutcome::Declined => Some(body.effects.clone()),
        }
        .unwrap_or_default();
        cursor.enter("lower.program.optional-cost.gated-offer");
        cursor.require(
            declined_when_not_offered
                .iter()
                .all(|effect| effect.get("id").is_none() && effect.get("bind").is_none()),
            "a declined outcome without local results, which the ungated branch repeats",
        )?;
        let mut lowered = lower_optional_action(
            cursor,
            player,
            vec![payment.clone()],
            outcome,
            body,
            otherwise,
        )?;
        lowered.effects = vec![json!({
            "kind": "conditional",
            "condition": condition,
            "then": lowered.effects,
            "else": declined_when_not_offered,
        })];
        return Ok(lowered);
    }
    // A permission whose one instruction is the player's own fixed payment
    // (`that player may pay {2}. If the player doesn't, ...`) is the shared
    // optional resolution cost program: one concept, one primitive, whether
    // the payment was read as a cost block or as a payment instruction.
    if let [payment] = action.as_slice()
        && payment["kind"] == "payCost"
        && payment["player"] == player
        && payment["cost"].is_object()
    {
        let mut decisions = Vec::new();
        let (effects, decline) = match outcome {
            PerformanceOutcome::Performed | PerformanceOutcome::Declined => {
                decisions.extend(body.decisions);
                let otherwise = otherwise.map(|otherwise| {
                    decisions.extend(otherwise.decisions);
                    otherwise.effects
                });
                let (effects, decline) = complementary_effects(outcome, body.effects, otherwise);
                (effects, decline.unwrap_or_default())
            }
            PerformanceOutcome::Reflexive => (vec![reflexive_trigger(&player, body)], vec![]),
        };
        cursor.enter("lower.program.optional-cost.declarations");
        require_distinct_declarations(
            cursor,
            &decisions,
            "distinct declaration ids across the outcome and its complement",
        )?;
        return Ok(LoweredEffectSequence {
            decisions,
            effects: vec![json!({
                "kind": "optionalPayCostPerformEffects",
                "player": player,
                "cost": payment["cost"].clone(),
                "effects": effects,
                "declineEffects": decline,
            })],
        });
    }
    // Both sentences were lowered independently; a runtime binding or
    // decision produced by the instruction must not be shadowed by its outcome.
    let instruction =
        measured_outcome_instruction(cursor, &action, &body, OutcomeInstructionRole::Optional)?;
    if let Some(otherwise) = otherwise.as_ref() {
        measured_outcome_instruction(cursor, &action, otherwise, OutcomeInstructionRole::Optional)?;
    }
    let mut decisions = Vec::new();
    let (performed, declined) = match outcome {
        PerformanceOutcome::Performed | PerformanceOutcome::Declined => {
            decisions.extend(body.decisions);
            let otherwise = otherwise.map(|otherwise| {
                decisions.extend(otherwise.decisions);
                otherwise.effects
            });
            complementary_effects(outcome, body.effects, otherwise)
        }
        PerformanceOutcome::Reflexive => (vec![reflexive_trigger(&player, body)], None),
    };
    cursor.enter("lower.program.optional-action.declarations");
    require_distinct_declarations(
        cursor,
        &decisions,
        "distinct declaration ids across the optional action and its outcome",
    )?;
    let mut effect = json!({
        "kind": "optionalAction",
        "player": player,
        "onPerformed": performed,
    });
    instruction.install(&mut effect);
    if let Some(declined) = declined {
        effect["onDeclined"] = Value::Array(declined);
    }
    Ok(LoweredEffectSequence {
        decisions,
        effects: vec![effect],
    })
}

/// `offerAction{players, action, onPerformed, onDeclined}` (CR 608.2d,
/// 101.4): the runtime offers the one instruction to each player of the
/// population in turn order, running it as that player's own, until one
/// actually performs it (measured like `optionalAction`); `onPerformed`
/// then resolves, else `onDeclined`, both as the controller's instructions.
/// The instruction declares nothing: a target declared while the ability is
/// put on the stack would be the controller's, never the offered player's.
fn lower_offered_action(
    cursor: &mut OracleTokenCursor<'_>,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
    action: LoweredEffectSequence,
    outcomes: [Option<LoweredEffectSequence>; 2],
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.offer.action");
    let [instruction] = action.effects.as_slice() else {
        return Err(cursor.fail("exactly one offered instruction"));
    };
    cursor.require(
        action.decisions.is_empty() && instruction.get("performer").is_none(),
        "an offered instruction without declarations, performed by the offered player",
    )?;
    // An offer keeps the witnesses it was proven with; the witnesses added
    // for a performer's own instruction (life loss, control, attach, a
    // modified object) are not offered to other players yet. Damage is: its
    // witness reads the damage records the offered run dealt (CR 120.1),
    // whoever controls it, and its recipient `you` is the offered player
    // (`any opponent may have it deal 4 damage to them`, CR 608.2c).
    if !optional_action_measured(instruction)
        || matches!(
            instruction["kind"].as_str(),
            Some(
                "loseLife"
                    | "gainControlPermanent"
                    | "attachPermanent"
                    | "modifyPowerToughness"
                    | "grantKeyword"
                    | "castAnyNumber"
            )
        )
    {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::MeasuredPerformance,
            "an offered instruction whose performance the runtime measures",
        ));
    }
    cursor.enter("lower.program.offer.outcomes");
    cursor.require(
        outcomes.iter().any(Option::is_some),
        "an outcome of the offer (`If a player does` or `If no one does`)",
    )?;
    let instruction_names = local_result_names(instruction);
    let mut decisions = Vec::new();
    let mut branches = Vec::with_capacity(2);
    for outcome in outcomes {
        let Some(body) = outcome else {
            branches.push(None);
            continue;
        };
        cursor.require(
            !body.effects.is_empty()
                && body
                    .effects
                    .iter()
                    .all(|effect| local_result_names(effect).is_disjoint(&instruction_names)),
            "a nonempty offer outcome with local results distinct from the instruction's",
        )?;
        decisions.extend(body.decisions);
        branches.push(Some(body.effects));
    }
    cursor.enter("lower.program.offer.declarations");
    require_distinct_declarations(
        cursor,
        &decisions,
        "distinct declaration ids across the offer's outcomes",
    )?;
    // CR 102.3: `any other player` is every player but the controller.
    let players = if excluding_controller {
        json!({"kind": "playersExcept", "player": controller()})
    } else {
        lower_player_set_reference(players)
    };
    let mut effect = json!({
        "kind": "offerAction",
        "players": players,
        "action": instruction,
    });
    for (key, branch) in ["onPerformed", "onDeclined"].into_iter().zip(branches) {
        if let Some(effects) = branch {
            effect[key] = Value::Array(effects);
        }
    }
    Ok(LoweredEffectSequence {
        decisions,
        effects: vec![effect],
    })
}

/// Runtime binding and decision names (`bind`, `id`) produced inside an
/// effect. A declared-target reference names its declaration; it produces none.
fn local_result_names(effect: &Value) -> std::collections::BTreeSet<String> {
    fn walk(value: &Value, names: &mut std::collections::BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                // A reader names a result (`boundValue`: the amount an
                // instruction recorded), it does not produce one.
                let reference = matches!(
                    map.get("kind").and_then(Value::as_str),
                    Some("chosenTarget" | "chosenTargets" | "boundValue")
                );
                for (key, child) in map {
                    if let ("bind" | "id", Value::String(name)) = (key.as_str(), child)
                        && !reference
                    {
                        names.insert(name.clone());
                    }
                    walk(child, names);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, names)),
            _ => {}
        }
    }
    let mut names = std::collections::BTreeSet::new();
    walk(effect, &mut names);
    names
}

/// `When you do, if CONDITION, ...` (CR 603.4, 603.12): the intervening
/// condition of the one reflexive ability the outcome creates. The runtime
/// checks it when the reflexive ability would trigger and as it resolves.
/// It reads no declaration of the reflexive body, so it is lowered with no
/// object bindings, like a printed trigger's guard.
fn install_reflexive_guard(
    cursor: &mut OracleTokenCursor<'_>,
    guard: Option<&SentenceConditionNode>,
    mut lowered: LoweredEffectSequence,
) -> MachineResult<LoweredEffectSequence> {
    fn install(effect: &mut Value, condition: &Value, installed: &mut usize) {
        match effect {
            Value::Object(map)
                if map.get("kind").and_then(Value::as_str) == Some("createReflexiveTrigger") =>
            {
                if let Some(ability) = map.get_mut("ability").and_then(Value::as_object_mut) {
                    ability.insert("condition".to_string(), condition.clone());
                    *installed += 1;
                }
            }
            Value::Object(map) => map
                .values_mut()
                .for_each(|child| install(child, condition, installed)),
            Value::Array(items) => items
                .iter_mut()
                .for_each(|child| install(child, condition, installed)),
            _ => {}
        }
    }
    let Some(guard) = guard else {
        return Ok(lowered);
    };
    cursor.enter("lower.program.reflexive.guard");
    let condition = lower_sentence_condition(
        cursor,
        guard,
        &ConditionObjectBindings {
            permanent_targets: &[],
            card_targets: &[],
            card_focus: None,
            previous_action_result: None,
        },
    )?;
    // A pronoun of the guard names the instruction's own object as much as
    // the enclosing trigger's event object (`put a quest counter on this
    // enchantment. When you do, if it has four or more quest counters`): the
    // shared trigger-guard reader binds it to the event object, an
    // antecedent the reflexive frame does not prove.
    fn reads_event_object(value: &Value) -> bool {
        match value {
            Value::Object(map) => {
                matches!(
                    map.get("kind").and_then(Value::as_str),
                    Some("observedEventObject" | "eventObject" | "triggeringPermanent")
                ) || map.values().any(reads_event_object)
            }
            Value::Array(items) => items.iter().any(reads_event_object),
            _ => false,
        }
    }
    cursor.require(
        !reads_event_object(&condition),
        "a reflexive intervening `if` without a pronoun whose antecedent the reflexive frame does not prove",
    )?;
    let mut installed = 0;
    lowered
        .effects
        .iter_mut()
        .for_each(|effect| install(effect, &condition, &mut installed));
    cursor.require(
        installed == 1,
        "one reflexive ability that the intervening `if` conditions",
    )?;
    Ok(lowered)
}

/// CR 603.12: a reflexive ability created by a resolving ability chooses its
/// own targets when it is put on the stack.
pub(in crate::oracle::canonical) fn reflexive_trigger(
    player: &Value,
    lowered: LoweredEffectSequence,
) -> Value {
    let mut ability = json!({
        "kind": "triggeredAbility",
        "source": self_ref(),
        "event": { "kind": "reflexiveTriggerCreated", "object": self_ref() },
        "effects": lowered.effects,
    });
    if !lowered.decisions.is_empty() {
        ability["declaration"] = json!({
            "kind": "castingDeclaration",
            "decisions": lowered.decisions,
        });
    }
    json!({
        "kind": "createReflexiveTrigger",
        "source": self_ref(),
        "controller": player.clone(),
        "ability": ability,
    })
}

/// Each step owns its declarations and effects; steps run in written order.
/// Declarations are ability-wide, so their ids must stay distinct.
pub(in crate::oracle::canonical) fn concatenate_program_steps(
    cursor: &mut OracleTokenCursor<'_>,
    steps: Vec<LoweredEffectSequence>,
) -> MachineResult<LoweredEffectSequence> {
    let mut program = LoweredEffectSequence {
        decisions: Vec::new(),
        effects: Vec::new(),
    };
    let mut ids = std::collections::BTreeSet::new();
    for step in steps {
        cursor.enter("lower.program.steps.declarations");
        for decision in &step.decisions {
            if let Some(id) = decision["id"].as_str() {
                cursor.require(
                    ids.insert(id.to_string()),
                    "distinct declaration ids across independent program steps",
                )?;
            }
        }
        program.decisions.extend(step.decisions);
        program.effects.extend(step.effects);
    }
    // `As many times as you choose, you may exile ... If the total mana
    // value of the cards exiled this way ...`: a later step restating what
    // the repeated instruction did reads every performance (CR 608.2d).
    cursor.enter("lower.program.chosen-repetition.results");
    bind_repeated_results(&mut program.effects).map_err(|expected| cursor.fail(expected))?;
    // `You may VERB. If you do or ...`: an outcome whose producer is the
    // previous step's instruction (`optional_outcome.rs`).
    resolve_program_optional_outcomes(cursor, &mut program.effects)?;
    // `You may reveal that card. If a creature card is revealed this way`: a
    // restated result of the optional instruction before it.
    cursor.enter("lower.action-result.optional-producer");
    absorb_optional_result_conditions(&mut program.effects)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.enter("lower.program.steps.created-tokens");
    super::bind_created_token_readers(&mut program.effects)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.enter("lower.program.steps.created-turn");
    super::bind_created_turn_readers(&mut program.effects)
        .map_err(|expected| cursor.fail(expected))?;
    Ok(program)
}

/// `repeatWhileChosen` (CR 608.2d): the controller's optional instruction
/// a chosen repetition's sequence lowered first becomes the loop's body;
/// its player chooses before every performance, and the later actions run
/// once after the loop. Every binding the body defines is accumulated over
/// the performances, so a later action reads all of them. A first action
/// that is not one plain optional instruction (a conditional, a declined
/// program, a once-each-turn limit) fails explicitly.
fn lower_chosen_repetition(
    cursor: &mut OracleTokenCursor<'_>,
    mut lowered: LoweredEffectSequence,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.chosen-repetition");
    // An optional instruction whose result a later sentence reads first
    // binds that result's declined default (`optionalCards`, no cards). The
    // loop binds every accumulated result, empty after no performance, so
    // the default is subsumed by the loop and dropped.
    while lowered.effects.len() > 1
        && lowered.effects[0]["kind"] == "bind"
        && lowered.effects[1]["kind"] == "optionalEffects"
        && lowered.effects[1]["effects"]
            .as_array()
            .is_some_and(|effects| {
                super::card_action::defined_binding_names(effects)
                    .contains_key(lowered.effects[0]["id"].as_str().unwrap_or_default())
            })
    {
        lowered.effects.remove(0);
    }
    let Some(optional) = lowered.effects.first() else {
        return Err(cursor.fail("one optional instruction the player chooses to repeat"));
    };
    cursor.require(
        optional["kind"] == "optionalEffects"
            && optional.get("onDeclined").is_none()
            && optional.get("oncePerTurn").is_none()
            && optional.get("revealSource").is_none()
            && optional["effects"]
                .as_array()
                .is_some_and(|effects| !effects.is_empty()),
        "one plain optional instruction the player chooses to repeat",
    )?;
    let effects = optional["effects"].as_array().cloned().unwrap_or_default();
    let player = optional["player"].clone();
    let accumulate = super::card_action::defined_binding_names(&effects)
        .into_keys()
        .collect::<Vec<_>>();
    lowered.effects[0] = json!({
        "kind": "repeatWhileChosen",
        "player": player,
        "effects": effects,
        "accumulate": accumulate,
    });
    Ok(lowered)
}

/// Binds the pending restated results (`the cards exiled this way`) a step
/// after a chosen repetition reads to the repeated instruction's one action
/// recording that verb. The action binds its objects each performance and
/// the loop accumulates them (`accumulate`), so the reader sees the union
/// (CR 608.2c, 608.2d). Another action of the verb between the loop and the
/// reader is the nearer producer and is left to the other binders; an
/// origin slot, or no single recording action, fails explicitly.
fn bind_repeated_results(effects: &mut [Value]) -> Result<(), &'static str> {
    fn pending(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_OBJECTS) {
                    if !found.contains(value) {
                        found.push(value.clone());
                    }
                    return;
                }
                map.values().for_each(|child| pending(child, found));
            }
            Value::Array(items) => items.iter().for_each(|child| pending(child, found)),
            _ => {}
        }
    }
    fn rewrite(value: &mut Value, pending: &Value, bound: &Value) {
        if value == pending {
            *value = bound.clone();
            return;
        }
        match value {
            Value::Object(map) => map
                .values_mut()
                .for_each(|child| rewrite(child, pending, bound)),
            Value::Array(items) => items
                .iter_mut()
                .for_each(|child| rewrite(child, pending, bound)),
            _ => {}
        }
    }
    for loop_index in 0..effects.len() {
        if effects[loop_index]["kind"] != "repeatWhileChosen" {
            continue;
        }
        for reader in loop_index + 1..effects.len() {
            let mut found = Vec::new();
            pending(&effects[reader], &mut found);
            for result in found {
                let verb = result["verb"]
                    .as_str()
                    .and_then(ActionResultVerb::from_ir_name)
                    .ok_or("a known restated verb")?;
                if effects[loop_index + 1..reader]
                    .iter()
                    .any(|between| records_restated_result(verb, between))
                {
                    continue;
                }
                if result.get("origin").is_some() || result.get("performer").is_some() {
                    return Err(
                        "a restated result of a chosen repetition without an origin or performer slot",
                    );
                }
                let body = effects[loop_index]["effects"]
                    .as_array_mut()
                    .ok_or("a chosen repetition with a body")?;
                let producers = body
                    .iter()
                    .enumerate()
                    .filter(|(_, member)| verb.records_result(member))
                    .map(|(position, _)| position)
                    .collect::<Vec<_>>();
                let [position] = producers.as_slice() else {
                    return Err(
                        "one action of the repeated instruction recording the restated objects",
                    );
                };
                let binding = match body[*position].get("bind").and_then(Value::as_str) {
                    Some(existing) => existing.to_owned(),
                    None => {
                        let binding = format!("repeatedResult:{loop_index}.{position}");
                        body[*position]["bind"] = json!(binding);
                        binding
                    }
                };
                let accumulate = effects[loop_index]["accumulate"]
                    .as_array_mut()
                    .ok_or("a chosen repetition that accumulates its results")?;
                if !accumulate.iter().any(|name| name == binding.as_str()) {
                    accumulate.push(json!(binding));
                }
                let filter = result.get("where").cloned().unwrap_or(Value::Null);
                let bound = if result.get(ACTION_RESULT_AGGREGATE_FIELD).is_some() {
                    return Err(
                        "a restated count or total, not an aggregate, of a chosen repetition",
                    );
                } else if let Some(property) = result.get("total") {
                    let mut total = json!({
                        "kind": "sumBoundObjectProperty",
                        "binding": binding,
                        "property": property,
                    });
                    if !filter.is_null() {
                        total["where"] = filter;
                    }
                    total
                } else if result.get("lastKnown").and_then(Value::as_bool) == Some(true) {
                    json!({
                        "kind": "countBoundObjectsLastKnown",
                        "binding": binding,
                        "where": filter,
                    })
                } else {
                    let objects = json!({ "kind": "boundObjects", "binding": binding });
                    json!({
                        "kind": "countObjects",
                        "objects": if filter.is_null() {
                            objects
                        } else {
                            json!({ "kind": "filterObjects", "objects": objects, "where": filter })
                        },
                    })
                };
                rewrite(&mut effects[reader], &result, &bound);
            }
        }
    }
    Ok(())
}

/// Contextual parents lower the same sequence with their declaration policy,
/// then reuse this sole optional-control wrapper without reparsing children.
pub(in crate::oracle::canonical) fn wrap_lowered_effect_program(
    cursor: &mut OracleTokenCursor<'_>,
    program: &EffectProgramNode,
    lowered: LoweredEffectSequence,
) -> MachineResult<LoweredEffectSequence> {
    match program {
        EffectProgramNode::Sequence(_) => Ok(lowered),
        // CR 701.38a: the sentence's one procedure starts with that player.
        EffectProgramNode::TurnOrder { start, .. } => {
            cursor.enter("lower.program.turn-order");
            let mut lowered = lowered;
            super::apply_turn_order(&mut lowered.effects, *start)
                .map_err(|expected| cursor.fail(expected))?;
            Ok(lowered)
        }
        EffectProgramNode::Steps(_) => {
            cursor.enter("lower.program.steps");
            Err(cursor.fail("program steps lowered one step at a time"))
        }
        EffectProgramNode::Alternatives { .. } => {
            cursor.enter("lower.program.alternatives");
            Err(cursor.fail("coordinated alternatives lowered with their options"))
        }
        EffectProgramNode::ChoiceProcedure(_) => {
            cursor.enter("lower.program.choice-procedure");
            Err(cursor.fail("a choice procedure lowered as its own program step"))
        }
        EffectProgramNode::Offer { .. } => {
            cursor.enter("lower.program.offer");
            Err(cursor.fail("an offer lowered with its outcome sentences"))
        }
        EffectProgramNode::CreatedReplacement { .. } => {
            cursor.enter("lower.program.created-replacement");
            Err(cursor.fail("a created replacement lowered as its own program step"))
        }
        EffectProgramNode::OncePerTurn { .. } => {
            cursor.enter("lower.program.once-each-turn");
            Err(cursor.fail("a once-each-turn rider lowered around its program's steps"))
        }
        EffectProgramNode::ChosenRepetition { .. } => {
            cursor.enter("lower.program.chosen-repetition");
            Err(cursor.fail("a chosen repetition lowered as its own program step"))
        }
        // The modal body of a reflexive ability: its written sequence is
        // empty, and its modes are the shared modal lowering.
        EffectProgramNode::Modal { modal, .. } => {
            cursor.enter("lower.program.reflexive.modal");
            cursor.require(
                lowered.decisions.is_empty() && lowered.effects.is_empty(),
                "a modal reflexive body without a written sequence of its own",
            )?;
            lower_effect_sequence_modal(cursor, modal)
        }
        EffectProgramNode::Outcome {
            producer: OutcomeProducer::Action(_),
            ..
        } => {
            cursor.enter("lower.program.optional-action");
            Err(cursor.fail("an outcome action lowered with its action sentence"))
        }
        EffectProgramNode::Outcome {
            permission,
            producer: OutcomeProducer::Cost(cost),
            outcome,
            body,
            otherwise,
            guard,
            ..
        } => {
            cursor.enter("lower.program.optional-cost.complement");
            cursor.require(
                otherwise.is_none(),
                "a complementary outcome lowered with its own sentence",
            )?;
            let lowered = wrap_lowered_effect_program(cursor, body, lowered)?;
            let lowered = lower_optional_cost_outcome(
                cursor,
                permission.as_ref(),
                cost,
                *outcome,
                lowered,
                None,
            )?;
            install_reflexive_guard(cursor, guard.as_ref(), lowered)
        }
        EffectProgramNode::Optional { player, body } => {
            cursor.enter("lower.program.optional.actor");
            let player = lower_optional_program_player(cursor, player)?;
            let lowered = wrap_lowered_effect_program(cursor, body, lowered)?;
            cursor.enter("lower.program.optional.effects");
            cursor.require(
                !lowered.effects.is_empty(),
                "a nonempty optional effect program",
            )?;
            // `you may ACTION if CONDITION`: the condition gates the
            // permission itself, so the performer is asked only when it holds.
            if let [conditional] = lowered.effects.as_slice()
                && conditional["kind"] == "conditional"
                && conditional["else"].as_array().is_some_and(Vec::is_empty)
                && conditional["then"]
                    .as_array()
                    .is_some_and(|then| !then.is_empty())
            {
                let mut conditional = conditional.clone();
                let then = conditional["then"].take();
                conditional["then"] = json!([{
                    "kind": "optionalEffects", "player": player,
                    "effects": then,
                }]);
                return Ok(LoweredEffectSequence {
                    decisions: lowered.decisions,
                    effects: vec![conditional],
                });
            }
            // Targets are mandatory declarations even when the action will
            // later be declined. Only execution is wrapped by permission.
            Ok(LoweredEffectSequence {
                decisions: lowered.decisions,
                effects: vec![json!({
                    "kind": "optionalEffects", "player": player,
                    "effects": lowered.effects,
                })],
            })
        }
    }
}

/// `optionalPayCostPerformEffects`: the payer may pay the resolution cost;
/// the outcome program (and its complement, when written) runs on whether
/// the cost was actually paid.
fn lower_optional_cost_outcome(
    cursor: &mut OracleTokenCursor<'_>,
    permission: Option<&LocalPlayerReference>,
    cost: &ResolutionCostNode,
    outcome: PerformanceOutcome,
    lowered: LoweredEffectSequence,
    otherwise: Option<LoweredEffectSequence>,
) -> MachineResult<LoweredEffectSequence> {
    cursor.enter("lower.program.optional-cost.actor");
    let player =
        permission.ok_or_else(|| cursor.fail("a permission that offers the resolution cost"))?;
    let player = lower_optional_program_player(cursor, player)?;
    cursor.enter("lower.program.optional-cost.effects");
    cursor.require(
        !lowered.effects.is_empty()
            && otherwise
                .as_ref()
                .is_none_or(|otherwise| !otherwise.effects.is_empty()),
        "a nonempty optional-cost outcome program",
    )?;
    // The object the payment moved, read by the outcome (CR 608.2h).
    let mut lowered = lowered;
    let paid_object = bind_resolution_cost_readers(&mut lowered.decisions)
        | bind_resolution_cost_readers(&mut lowered.effects);
    // The complement names the one target the written outcome declared.
    let mut otherwise = otherwise;
    if let Some(otherwise) = otherwise.as_mut() {
        cursor.enter("lower.program.optional-cost.complement-target");
        resolve_prior_step_target_readers(&lowered.decisions, &mut otherwise.effects)
            .map_err(|expected| cursor.fail(expected))?;
    }
    let written_cost = cost;
    let cost = lower_resolution_cost(cost).map_err(|expected| cursor.fail(expected))?;
    // A resolution payment of {X}: its payer chooses X while paying (CR
    // 107.3, as CR 601.2b/602.2b do for a cast or an activation). The choice
    // is this program's own `xValue` producer, read by its outcome.
    let (chosen_x, cost) = chosen_x_payment(&player, written_cost, cost);
    let (decisions, effects, decline) = match outcome {
        // Targets of an ordinary outcome belong to the enclosing ability
        // and are declared when it is put on the stack.
        PerformanceOutcome::Performed | PerformanceOutcome::Declined => {
            let mut decisions = lowered.decisions;
            let otherwise = otherwise.map(|otherwise| {
                decisions.extend(otherwise.decisions);
                otherwise.effects
            });
            let (effects, decline) = complementary_effects(outcome, lowered.effects, otherwise);
            (decisions, effects, decline.unwrap_or_default())
        }
        // CR 603.12: the reflexive ability chooses its own targets when it
        // is put on the stack after the cost is paid.
        PerformanceOutcome::Reflexive => {
            (vec![], vec![reflexive_trigger(&player, lowered)], vec![])
        }
    };
    cursor.enter("lower.program.optional-cost.declarations");
    require_distinct_declarations(
        cursor,
        &decisions,
        "distinct declaration ids across the outcome and its complement",
    )?;
    let mut program = json!({
        "kind": "optionalPayCostPerformEffects",
        "player": player,
        "cost": cost,
        "effects": effects,
        "declineEffects": decline,
    });
    if paid_object {
        program["bindPaidObject"] = json!(RESOLUTION_COST_PAID_OBJECT);
    }
    Ok(LoweredEffectSequence {
        decisions,
        effects: chosen_x.into_iter().chain([program]).collect(),
    })
}

/// `pay {X}` / `pay {X}{R}`: the payer chooses X, bounded by the mana they
/// could produce, then pays that much generic mana together with the
/// cost's other symbols (`manaCost`). Any other cost is unchanged; a cost
/// with several {X} symbols keeps them and is refused by the payment
/// contract and the X binding validation.
fn chosen_x_payment(
    player: &Value,
    written: &ResolutionCostNode,
    cost: Value,
) -> (Option<Value>, Value) {
    let ResolutionCostNode::Payment(ResourcePaymentNode::Mana(mana)) = written else {
        return (None, cost);
    };
    let Some(rest) = mana.single_x_and_rest() else {
        return (None, cost);
    };
    let choice = json!({
        "kind": "chooseNumber",
        "id": "xValue",
        "player": player.clone(),
        "minimum": { "kind": "integer", "value": 0 },
        "maximum": { "kind": "potentialMana", "player": player.clone() },
    });
    let mut cost = json!({
        "kind": "payMana",
        "genericAmount": { "kind": "decisionResult", "decisionId": "xValue" },
    });
    if let Some(rest) = rest {
        cost["manaCost"] = json!(rest.as_oracle_cost());
    }
    (Some(choice), cost)
}

fn lower_optional_program_player(
    cursor: &mut OracleTokenCursor<'_>,
    player: &LocalPlayerReference,
) -> MachineResult<Value> {
    match player {
        LocalPlayerReference::Controller => Ok(controller()),
        // Another player the binding environment names chooses (the event's
        // player, an event object's controller); the runtime asks that player.
        LocalPlayerReference::Bound(reference) => {
            bound_player_reference_value(*reference, &[], &[])
                .ok_or_else(|| cursor.fail("a player named without a declaration of this program"))
        }
        LocalPlayerReference::ControllerOf(_) | LocalPlayerReference::ControllerOfQualified(_) => {
            Err(cursor.fail("the ability controller for this optional program"))
        }
    }
}

/// One resolution cost program (`CostProgram` schema). The payer is the
/// enclosing program's player, so no cost carries its own payer. `Err`
/// names the payment a written cost has no resolution program for (an
/// evaluated life amount, an unrepresented scaled mana amount); the parent
/// refuses the ability with it.
pub(in crate::oracle::canonical) fn lower_resolution_cost(
    cost: &ResolutionCostNode,
) -> Result<Value, &'static str> {
    Ok(match cost {
        ResolutionCostNode::Payment(ResourcePaymentNode::Mana(mana)) => {
            lower_resource_mana_payment(mana)
        }
        ResolutionCostNode::Payment(ResourcePaymentNode::Life(life)) => {
            let amount = life.fixed_amount().ok_or(
                "a fixed life payment (an evaluated life amount has no resolution-cost route)",
            )?;
            json!({ "kind": "payLife", "amount": integer(amount) })
        }
        ResolutionCostNode::Payment(ResourcePaymentNode::PlayerCounters(counters)) => {
            lower_resource_player_counter_payment(counters, None)
                .ok_or("a fixed number of player counters")?
        }
        ResolutionCostNode::Sacrifice {
            object,
            exclude_source,
        } => {
            let mut value = json!({
                "kind": "sacrificePermanent",
                "where": lower_permanent_object_predicate(&object.predicate),
            });
            if *exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        ResolutionCostNode::SacrificeSource => json!({
            "kind": "sacrificePermanent",
            "permanent": self_ref(),
        }),
        ResolutionCostNode::ReturnToHand {
            object,
            exclude_source,
        } => {
            let mut value = json!({
                "kind": "returnPermanentToOwnersHand",
                "where": lower_permanent_object_predicate(&object.predicate),
            });
            if *exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        ResolutionCostNode::ExilePermanent {
            object,
            exclude_source,
        } => {
            let mut value = json!({
                "kind": "exileControlledPermanent",
                "where": lower_permanent_object_predicate(&object.predicate),
            });
            if *exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        // The unrestricted card selector lowers to `null` (any card).
        ResolutionCostNode::DiscardHand => json!({ "kind": "discardHand" }),
        ResolutionCostNode::DiscardCard { filter } => json!({
            "kind": "discardCard",
            "where": lower_card_object_predicate(filter),
        }),
        ResolutionCostNode::TapObjects(tap) => {
            let filter = lower_permanent_object_predicate(&tap.object.predicate);
            let mut value = if tap.count == 1 {
                json!({ "kind": "tap", "where": filter })
            } else {
                json!({ "kind": "tapPermanents", "count": integer(tap.count), "where": filter })
            };
            if tap.exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        ResolutionCostNode::Blight { amount } => json!({
            "kind": "putCounters",
            "counter": "-1/-1",
            "count": integer(*amount),
            "where": card_type("Creature"),
        }),
        // `any`: one counter of a kind the payer chooses among the source's.
        ResolutionCostNode::RemoveSourceCounters { counter, count } => json!({
            "kind": "removeCounters",
            "permanent": self_ref(),
            "counter": counter.as_ref().map_or("any", |counter| counter.as_str()),
            "count": integer(*count),
        }),
        ResolutionCostNode::ExileCard {
            filter,
            zone,
            exclude_source,
        } => {
            let mut value = json!({
                "kind": "exileCard",
                "zone": match zone {
                    PaymentOriginZone::Hand => "hand",
                    PaymentOriginZone::Graveyard => "graveyard",
                },
                "where": lower_card_object_predicate(filter),
            });
            if *exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        // The activation cost schema of the keyword action (one payment
        // concept, `abilities/keyword_action_cost_native.rs`).
        ResolutionCostNode::KeywordAction(action) => {
            crate::oracle::canonical::abilities::keyword_action_cost_native::lower_keyword_action_activation_cost(action)
        }
        ResolutionCostNode::Mill { count } => json!({
            "kind": "millCards",
            "count": integer(*count),
        }),
        ResolutionCostNode::ExileGraveyardTop { filter } => json!({
            "kind": "exileTopMatchingGraveyardCard",
            "where": lower_card_object_predicate(filter),
        }),
        ResolutionCostNode::PutGraveyardCardsInLibrary {
            count,
            filter,
            position,
        } => json!({
            "kind": "putCardsInLibrary",
            "zone": "graveyard",
            "count": integer(*count),
            "where": lower_card_object_predicate(filter),
            "position": position.engine_position(),
        }),
        // Several objects chosen while paying, acted on together (CR
        // 118.3): the candidate filter, the chosen count bounds and the
        // constraints the whole chosen set satisfies.
        ResolutionCostNode::ChosenObjects(set) => {
            let (filter, zone) = match &set.candidates {
                ResolutionSetCandidates::Permanents(predicate) => {
                    (lower_permanent_object_predicate(predicate), None)
                }
                ResolutionSetCandidates::Cards { filter, zone } => {
                    (lower_card_object_predicate(filter), Some(*zone))
                }
            };
            let mut value = json!({
                "kind": "payChosenObjects",
                "action": set.action.engine_action(),
                // Count bounds are plain integers, as the bounds of every
                // chosen set the runtime enumerates (`chooseTargets`).
                "minimum": set.minimum,
                "maximum": set.maximum.map_or(Value::Null, |maximum| json!(maximum)),
                "where": filter,
            });
            if let Some(zone) = zone {
                value["zone"] = json!(match zone {
                    PaymentOriginZone::Hand => "hand",
                    PaymentOriginZone::Graveyard => "graveyard",
                });
            }
            if !set.constraints.is_empty() {
                value["setConstraints"] = Value::Array(
                    set.constraints
                        .iter()
                        .map(|constraint| {
                            lower_permanent_object_predicate(&ObjectPredicate::Qualifier(
                                constraint.clone(),
                            ))
                        })
                        .collect(),
                );
            }
            if set.exclude_source {
                value["excludeSource"] = json!(true);
            }
            value
        }
        ResolutionCostNode::Sequence(parts) => json!({
            "kind": "costSequence",
            "costs": parts
                .iter()
                .map(lower_resolution_cost)
                .collect::<Result<Vec<_>, _>>()?,
        }),
        // The `unless` lowering proves the scaled amount lowers first
        // (`lower_unless_cost`); a payment without its amount is refused by
        // the runtime cost decoder, never paid as a fixed cost.
        ResolutionCostNode::ScaledMana { base, per, count } => {
            lower_scaled_mana_payment(base.as_ref(), per, count)
                .ok_or("a scaled mana amount the shared numeric lowering represents")?
        }
    })
}

/// The id of the last `where X is ...` definition a lowered producer binds
/// at any depth (`bind` with a where-X id), if any.
fn producer_where_x_binding(effects: &[Value]) -> Option<String> {
    fn visit(value: &Value, found: &mut Option<String>) {
        match value {
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some("bind")
                    && let Some(id) = map.get("id").and_then(Value::as_str)
                    && id.starts_with(crate::oracle::contextual_binding::WHERE_X_BINDING_ID)
                {
                    *found = Some(id.to_owned());
                }
                map.values().for_each(|child| visit(child, found));
            }
            Value::Array(items) => items.iter().for_each(|child| visit(child, found)),
            _ => {}
        }
    }
    let mut found = None;
    effects.iter().for_each(|effect| visit(effect, &mut found));
    found
}

/// Names the producer's defined X in an outcome body that reads X and
/// defines none of its own (CR 107.3, 608.2c): the body is a later sentence
/// of the same ability, and the definition's recorded value is read, not
/// evaluated again. A body without a producer definition keeps its X for
/// the card-context binding pass to prove or refuse.
fn resolve_producer_where_x_readers(producer: &[Value], body: &mut [Value]) {
    fn replace(value: &mut Value, id: &str) {
        if value.get("kind").and_then(Value::as_str) == Some("decisionResult")
            && value.get("decisionId").and_then(Value::as_str) == Some("xValue")
        {
            *value = json!({ "kind": "boundValue", "id": id });
            return;
        }
        match value {
            Value::Object(map) => map.values_mut().for_each(|child| replace(child, id)),
            Value::Array(items) => items.iter_mut().for_each(|child| replace(child, id)),
            _ => {}
        }
    }
    if producer_where_x_binding(body).is_some() {
        return;
    }
    let Some(id) = producer_where_x_binding(producer) else {
        return;
    };
    body.iter_mut().for_each(|effect| replace(effect, &id));
}
