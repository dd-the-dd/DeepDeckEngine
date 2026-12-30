//! Ordinary resolution action. Costs retain their separate payer contract.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SacrificeEffectNode {
    Source(SacrificeSourceEffectNode),
    /// `sacrifice N QUERY`, or a range the sacrificing player picks from
    /// (`sacrifice any number of artifacts`, `up to three creatures`).
    Selected {
        object: ObjectQueryNode,
        count: SelectionCount,
    },
    /// `sacrifice all|each [other] QUERY`: every permanent of the query the
    /// sacrificing player controls, with no choice (CR 701.21a, 608.2c).
    /// `object.exclude_source` carries `other`.
    Every {
        object: ObjectQueryNode,
    },
    /// `sacrifice them|those creatures|that token|that creature`: the
    /// objects an earlier action of the program bound (CR 608.2c), read by
    /// the shared binding environment. Only the ones the sacrificing player
    /// still controls are sacrificed (CR 701.21a).
    Bound(PermanentEffectReference),
}

pub(in crate::oracle::canonical) fn recognize_ordinary_sacrifice_effect(
    cursor: &mut OracleTokenCursor<'_>,
    names: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    antecedent: Option<&LocalObjectReference>,
) -> MachineResult<SacrificeEffectNode> {
    // Probe only the operand's typed reference head; the original source
    // reader retains aliases, diagnostics, and its exact semantic node.
    let mut probe = cursor.clone();
    crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Sacrifice,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    // `sacrifice it` whose pronoun the program's one binding environment
    // resolves to another single object (the event's creature, an earlier
    // action's object, CR 608.2c) is the bound sacrifice below, never the
    // source. A plural antecedent (`create two tokens. Sacrifice it.`) is a
    // number mismatch and keeps the source reader's diagnostic.
    let pronoun_names_another_object = antecedent.is_none()
        && probe
            .peek()
            .is_some_and(super::reference::is_source_anaphor)
        && matches!(
            resolve_pronoun_antecedent(&installed_binding_environment(&probe)),
            Ok(reference) if !matches!(reference, PermanentEffectReference::Source(_))
                && singular_reference(reference)
        );
    if (!pronoun_names_another_object
        && source_or_anaphor_reference_starts_at(
            probe.position(),
            probe.peek(),
            names,
            name_failure,
        ))
        || (antecedent.is_some() && definite_object_anaphor_starts(&probe))
    {
        return recognize_sacrifice_source_effect(cursor, names, name_failure, antecedent)
            .map(SacrificeEffectNode::Source);
    }
    let read = |cursor: &mut OracleTokenCursor<'_>| {
        source_sacrifice::atomic_action::recognize_sacrifice_action(cursor, |cursor| {
            let mut operand = recognize_selected_sacrifice_operand(
                cursor,
                SacrificeOperandOwner::AbilityController,
            )?;
            // `of their choice`, kept by a performer's person shift: the
            // acting player chooses, as it always does here (CR 101.4).
            let marker = ["of", "their", "choice"]
                .iter()
                .enumerate()
                .all(|(offset, word)| {
                    cursor
                        .peek_ahead(offset)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                });
            if marker {
                source_sacrifice::atomic_action::selection_method::recognize_acting_player_choice_marker(
                    cursor,
                )?;
                // `a permanent of their choice that shares a card type with
                // it`: the shared postnominal list of the operand continues
                // after the chooser marker.
                if let SacrificeEffectNode::Selected { object, count } = &mut operand {
                    cursor.enter("effect.sacrifice.postnominal");
                    let plural = count.is_plural();
                    object.predicate = continue_unrelated_predicate(
                        cursor,
                        ObjectQueryContext::ORDINARY,
                        object.predicate.clone(),
                        plural,
                    )?;
                }
            }
            Ok(operand)
        })
    };
    let action = match cursor.attempt(read) {
        Ok(action) => action,
        // `sacrifice a creature, an artifact, and a land`: each headed object
        // is its own quantity. The first operand ends at the next headed
        // object; the sequence reads the others with the verb elided.
        Err(failure) => match independent_sacrifice_operand_end(cursor) {
            Some(end) => cursor.bounded(end, read)?,
            None => return Err(failure),
        },
    };
    Ok(action.operand)
}

fn is_indefinite_article(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an")
}

/// The position of `, a|an`, `, and a|an` or `and a|an` that opens another
/// independently headed object in the current sentence, if any.
fn independent_sacrifice_operand_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    let raw = |index: usize| tokens.get(index).map(|token| token.raw.as_str());
    (0..tokens.len())
        .take_while(|index| !matches!(raw(*index), Some("." | ":" | ";" | "(")))
        .find(|index| match raw(*index) {
            Some(",") => {
                raw(index + 1).is_some_and(is_indefinite_article)
                    || (raw(index + 1).is_some_and(|word| word.eq_ignore_ascii_case("and"))
                        && raw(index + 2).is_some_and(is_indefinite_article))
            }
            Some(word) if word.eq_ignore_ascii_case("and") => {
                raw(index + 1).is_some_and(is_indefinite_article)
            }
            _ => false,
        })
        .filter(|index| *index > 0)
        .map(|index| cursor.position() + index)
}

/// One elided-verb operand of a sacrifice list, bounded like the first.
pub(in crate::oracle::canonical) fn recognize_elided_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<SacrificeEffectNode> {
    cursor.enter("effect.sacrifice.elided-operand");
    let read = |cursor: &mut OracleTokenCursor<'_>| {
        recognize_selected_sacrifice_operand(cursor, SacrificeOperandOwner::AbilityController)
    };
    match cursor.attempt(read) {
        Ok(operand) => Ok(operand),
        Err(failure) => match independent_sacrifice_operand_end(cursor) {
            Some(end) => cursor.bounded(end, read),
            None => Err(failure),
        },
    }
}

/// True after `sacrifice OBJECT` and a list connector when another headed
/// object follows: the verb is elided (`..., an artifact, and a land`).
pub(in crate::oracle::canonical) fn elided_sacrifice_operand_starts(
    cursor: &OracleTokenCursor<'_>,
    previous: Option<&LocalEffectNode>,
) -> bool {
    matches!(
        previous,
        Some(LocalEffectNode::Sacrifice(
            SacrificeEffectNode::Selected { .. }
        ))
    ) && cursor.peek().is_some_and(is_indefinite_article)
}

/// Whose permanents the operand ranges over. The acting player of an ordinary
/// effect is the ability controller, who may restate it (`a creature you
/// control`). A quantified player acts on its own permanents, so any explicit
/// controller relation would contradict the iteration binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SacrificeOperandOwner {
    AbilityController,
    ActingPlayer,
}

/// Shared quantity plus object-query operand of a selected sacrifice.
pub(in crate::oracle::canonical) fn recognize_selected_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
    owner: SacrificeOperandOwner,
) -> MachineResult<SacrificeEffectNode> {
    cursor.enter("effect.sacrifice.quantity");
    // `them`, `those tokens`, `that creature`: objects the program bound,
    // read through the shared binding environment. A quantified player's
    // own sacrifice ranges over its own permanents, never a bound object.
    if owner == SacrificeOperandOwner::AbilityController
        && let Some(bound) = recognize_bound_sacrifice_operand(cursor)?
    {
        return Ok(bound);
    }
    // `all|each [other] QUERY`: the shared universal noun phrase.
    if universal_sacrifice_operand_starts(cursor) {
        return recognize_every_sacrifice_operand(cursor, owner);
    }
    // A range the sacrificing player picks from (`any number of`, `one or
    // more`, `up to N`) is the shared quantity slot. Only the ability's
    // controller chooses one here: a quantified player's own sacrifice keeps
    // its stated count.
    let range = if owner == SacrificeOperandOwner::AbilityController {
        recognize_chosen_quantity_range(cursor)?
    } else {
        None
    };
    // `any number of other permanents`: the shared source exclusion after
    // the range, as after any chosen determiner.
    let mut leading_exclusion = range.is_some() && recognize_optional_source_exclusion(cursor)?;
    // The shared object determiner reads a stated count; the parent only
    // admits a chosen exact count. `another` is the shared source exclusion
    // of the ability controller's own choice.
    // `half the QUERY [of their choice], rounded up|down` (CR 107.1a): the
    // shared partitive quantity over this operand (`quantity_slot.rs`).
    let partitive = range.is_none() && partitive_half_starts(cursor);
    let count = match range {
        Some(range) => SelectionCount::Range(range),
        // A plural quota until the operand the count halves is read.
        None if partitive => {
            recognize_partitive_half(cursor)?;
            SelectionCount::Exactly(NumericExpression::from(2))
        }
        None => match recognize_object_determiner(cursor)? {
            // `another creature` (CR 109.2): the sacrificing controller
            // chooses among its permanents other than the source. A
            // quantified player's `another` contrasts with an earlier
            // object, not the source, and stays refused.
            Some(ObjectDeterminer::Chosen {
                quantity: ChosenObjectQuantity::Exactly(count),
                another,
            }) => {
                if another {
                    cursor.enter("effect.sacrifice.source-exclusion");
                    cursor.require(
                        owner == SacrificeOperandOwner::AbilityController,
                        "a source exclusion among the permanents of the source's controller",
                    )?;
                    leading_exclusion = true;
                } else if owner == SacrificeOperandOwner::AbilityController {
                    // `three other nonland permanents`: the source exclusion
                    // after a stated number (CR 109.2).
                    leading_exclusion = recognize_optional_source_exclusion(cursor)?;
                }
                SelectionCount::Exactly(count)
            }
            Some(ObjectDeterminer::Chosen { another: true, .. }) => {
                cursor.enter("effect.sacrifice.source-exclusion");
                return Err(cursor.fail("a sacrifice whose source exclusion this parent lowers"));
            }
            _ => {
                cursor.enter("effect.sacrifice.quantity.determiner");
                return Err(cursor.fail(
                "a sacrifice count: `a`, `an`, a number, X, `any number of`, `one or more` or `up to N`",
            ));
            }
        },
    };
    cursor.enter("effect.sacrifice.object-query");
    let context = ObjectQueryContext::shared_quota(&count.quota());
    // `that player sacrifices half the creatures they control`: the
    // restated `they` is the acting player whose permanents are halved.
    let mut query = if partitive && owner == SacrificeOperandOwner::ActingPlayer {
        super::read_with_acting_player(cursor, |cursor| {
            recognize_object_noun_query(cursor, context)
        })?
    } else {
        recognize_object_noun_query(cursor, context)?
    };
    // `a creature other than this creature`: the source is not a candidate.
    // `another creature other than this creature` states it twice.
    let postnominal_exclusion = query.take_source_exclusion();
    cursor.require(
        !(postnominal_exclusion && leading_exclusion),
        "one source exclusion for one sacrifice operand",
    )?;
    let exclude_source = postnominal_exclusion || leading_exclusion;
    cursor.require(
        !exclude_source || owner == SacrificeOperandOwner::AbilityController,
        "a source exclusion among the permanents of the source's controller",
    )?;
    let mut object = query.into_object_query(cursor)?;
    object.exclude_source = exclude_source;
    // The acting player restated (`half the creatures they control`, or
    // inherited from a superlative population: `a creature with the
    // greatest power among creatures they control`) is the acting player's
    // own permanents, the only ones it can sacrifice (CR 701.21a).
    let acting_player = Some(ObjectControllerScope::Player(RelatedPlayer::Bound(
        BoundPlayerReference::ActingPlayer,
    )));
    if owner == SacrificeOperandOwner::ActingPlayer && object.controller == acting_player {
        object.controller = None;
    }
    cursor.require(
        match owner {
            SacrificeOperandOwner::AbilityController => matches!(
                object.controller,
                None | Some(ObjectControllerScope::AbilityController)
            ),
            SacrificeOperandOwner::ActingPlayer => object.controller.is_none(),
        },
        match owner {
            SacrificeOperandOwner::AbilityController => {
                "a permanent controlled by the resolving ability's controller"
            }
            SacrificeOperandOwner::ActingPlayer => {
                "a permanent query without a controller relation (the acting player's own permanents)"
            }
        },
    )?;
    cursor.require(
        object.predicate.supports_domain(ObjectKind::Permanent)
            && object.predicate.has_nominal_head(),
        "a permanent query with a nominal head",
    )?;
    if partitive {
        cursor.enter("effect.sacrifice.partitive");
        // `of their choice`: the acting player chooses, as it always does.
        if ["of", "their", "choice"]
            .iter()
            .enumerate()
            .all(|(offset, word)| {
                cursor
                    .peek_ahead(offset)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            })
        {
            cursor.consume_phrase(&["of", "their", "choice"])?;
        }
        let rounding = recognize_partitive_rounding(cursor)?;
        let counted_controller = match owner {
            SacrificeOperandOwner::AbilityController => {
                Some(ObjectControllerScope::AbilityController)
            }
            SacrificeOperandOwner::ActingPlayer => acting_player,
        };
        let half = cursor.require_value(
            partitive_half_count(&object, counted_controller, rounding),
            "half the permanents of the sacrificing player",
        )?;
        return Ok(SacrificeEffectNode::Selected {
            object,
            count: SelectionCount::Exactly(half),
        });
    }
    Ok(SacrificeEffectNode::Selected { object, count })
}

/// `all QUERY` or `each QUERY` (not the distributive `each of`): the
/// universal determiner of the shared object noun phrase. Lexical only.
fn universal_sacrifice_operand_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("all"))
        || (cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("each"))
            && !cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("of")))
}

/// `sacrifice all|each [other] QUERY` (CR 701.21a): the shared object noun
/// phrase with its universal determiner over battlefield permanents. The
/// acting player's restated `they control` is that player's own
/// permanents; any other controller contradicts who sacrifices.
fn recognize_every_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
    owner: SacrificeOperandOwner,
) -> MachineResult<SacrificeEffectNode> {
    cursor.enter("effect.sacrifice.every");
    let read = |cursor: &mut OracleTokenCursor<'_>| {
        recognize_object_noun_phrase(
            cursor,
            ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Permanent]),
        )
    };
    let phrase = match owner {
        SacrificeOperandOwner::AbilityController => read(cursor)?,
        SacrificeOperandOwner::ActingPlayer => super::read_with_acting_player(cursor, read)?,
    };
    cursor.enter("effect.sacrifice.every.domain");
    cursor.require(
        matches!(phrase.determiner, Some(ObjectDeterminer::Universal { .. }))
            && phrase.domain == Some(ObjectKind::Permanent),
        "`all` or `each` and a battlefield-permanent query",
    )?;
    let exclude_source = phrase.exclude_source;
    let mut object = phrase.query.into_object_query(cursor)?;
    object.exclude_source = exclude_source;
    every_sacrifice_operand(cursor, object, owner)
}

/// Type-checks a universal sacrifice operand: whose permanents it ranges
/// over and that it names permanents.
fn every_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
    mut object: ObjectQueryNode,
    owner: SacrificeOperandOwner,
) -> MachineResult<SacrificeEffectNode> {
    cursor.enter("effect.sacrifice.every.controller");
    let acting_player = Some(ObjectControllerScope::Player(RelatedPlayer::Bound(
        BoundPlayerReference::ActingPlayer,
    )));
    if owner == SacrificeOperandOwner::ActingPlayer && object.controller == acting_player {
        object.controller = None;
    }
    cursor.require(
        match owner {
            SacrificeOperandOwner::AbilityController => matches!(
                object.controller,
                None | Some(ObjectControllerScope::AbilityController)
            ),
            SacrificeOperandOwner::ActingPlayer => object.controller.is_none(),
        },
        "the sacrificing player's own permanents (CR 701.21a)",
    )?;
    cursor.require(
        !object.exclude_source || owner == SacrificeOperandOwner::AbilityController,
        "a source exclusion among the permanents of the source's controller",
    )?;
    cursor.require(
        object.predicate.supports_domain(ObjectKind::Permanent)
            && object.predicate.has_nominal_head(),
        "a permanent query with a nominal head",
    )?;
    Ok(SacrificeEffectNode::Every { object })
}

/// `them`, `those creatures`, `that token`, `the tokens`, `that creature`,
/// `the creature you control`: the objects an earlier action of the program
/// bound, resolved by the shared binding environment the program installed
/// (CR 608.2c). A reference to the source is the source sacrifice. Nothing is claimed when
/// no reference head starts here; a head without its antecedent keeps the
/// resolver's committed diagnostic.
/// The operand of a named player's sacrifice that restates one object the
/// program bound (`that player sacrifices that creature`, `its controller
/// sacrifices it`): the same binding-environment reader as the ability
/// controller's `sacrifice it`. `Ok(None)` when no bound reference starts.
pub(in crate::oracle::canonical) fn recognize_referenced_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SacrificeEffectNode>> {
    recognize_bound_sacrifice_operand(cursor)
}

fn recognize_bound_sacrifice_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SacrificeEffectNode>> {
    let environment = installed_binding_environment(cursor);
    if object_set_reference_starts(cursor) {
        cursor.enter("effect.sacrifice.bound-set");
        return match recognize_object_set_reference(cursor, &environment)? {
            PermanentOperandNode::BoundReference(PermanentEffectReference::Source(source)) => Ok(
                Some(SacrificeEffectNode::Source(SacrificeSourceEffectNode { source })),
            ),
            PermanentOperandNode::BoundReference(reference) => {
                Ok(Some(SacrificeEffectNode::Bound(reference)))
            }
            // `those creatures` after `attacking creatures you control get
            // ...`: the set re-reads a battlefield query, which a delayed
            // sacrifice would evaluate again later (the creatures are no
            // longer attacking). Only an identity-bound set is sacrificed.
            _ => Err(cursor.fail(
                "an object set bound by identity (created tokens, moved cards, declared targets), not a re-read battlefield query",
            )),
        };
    }
    let reference = if bound_object_reference_starts(cursor) {
        cursor.enter("effect.sacrifice.bound-object");
        recognize_bound_object_reference(cursor, &environment)?
    } else if definite_description_starts(cursor) {
        cursor.enter("effect.sacrifice.definite-description");
        recognize_definite_description(cursor, &environment)?
    } else {
        return Ok(None);
    };
    Ok(Some(match reference {
        PermanentEffectReference::Source(source) => {
            SacrificeEffectNode::Source(SacrificeSourceEffectNode { source })
        }
        reference => SacrificeEffectNode::Bound(reference),
    }))
}

#[cfg(test)]
#[path = "ordinary_sacrifice_tests.rs"]
mod tests;
