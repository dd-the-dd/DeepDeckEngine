//! `sacrifices COUNT QUERY [of their choice]` performed by one acting player on
//! its own permanents. Singular and quantified subjects share this action tail;
//! the parent owns the subject, its population and every connector.
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::{
    ActingSubject, recognize_sacrifice_action_with_form,
    selection_method::recognize_acting_player_choice_marker,
};
use super::{
    NumericAtom, NumericExpression, ObjectQueryContext, ObjectQueryNode, SacrificeEffectNode,
    SacrificeOperandOwner, SelectionCount, continue_unrelated_predicate,
    recognize_referenced_sacrifice_operand, recognize_selected_sacrifice_operand,
};

/// The shared quantity and query own the operand; the chooser marker is only
/// recorded, because the acting player always chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerSacrificeActionNode {
    /// The stated count of a chosen sacrifice; zero (never read) for
    /// `PlayerSacrificeSelection::Every`.
    pub count: NumericExpression,
    pub object: ObjectQueryNode,
    pub explicit_choice: bool,
    pub selection: PlayerSacrificeSelection,
}

/// Whether the acting player chooses `count` permanents of the query, or
/// sacrifices every one of them with no choice (`sacrifices all creatures
/// they control`, CR 701.21a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerSacrificeSelection {
    Chosen,
    Every,
    /// `that player sacrifices that creature`, `its controller sacrifices
    /// it`: the one object the program bound, sacrificed only if the named
    /// player controls it (CR 701.21a). Read only after a singular player
    /// subject; `object` and `count` are an unread permanent placeholder.
    Referenced(super::PermanentEffectReference),
}

pub(in crate::oracle::canonical::automata) fn recognize_player_sacrifice_action(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerSacrificeActionNode> {
    recognize_player_sacrifice_action_with_form(cursor, ActingSubject::THIRD_SINGULAR)
}

/// The action tail of one named player (`that player`, `its controller`):
/// besides its own choice of permanents, the operand may restate one object
/// the program bound (`that creature`, `it`), read by the shared binding
/// environment. A quantified player never reads this operand.
pub(in crate::oracle::canonical::automata) fn recognize_singular_player_sacrifice_action_with_form(
    cursor: &mut OracleTokenCursor<'_>,
    verb_form: ActingSubject,
) -> MachineResult<PlayerSacrificeActionNode> {
    let action = recognize_sacrifice_action_with_form(cursor, verb_form, |cursor| {
        match recognize_referenced_sacrifice_operand(cursor)? {
            Some(operand) => Ok(operand),
            None => {
                recognize_selected_sacrifice_operand(cursor, SacrificeOperandOwner::ActingPlayer)
            }
        }
    })?;
    let reference = match action.operand {
        SacrificeEffectNode::Source(source) => {
            super::PermanentEffectReference::Source(source.source)
        }
        SacrificeEffectNode::Bound(reference) => reference,
        operand => return finish_player_sacrifice(cursor, operand),
    };
    cursor.enter("player-sacrifice.referenced");
    let explicit_choice = recognize_acting_player_choice_marker(cursor)?;
    cursor.require(
        !explicit_choice,
        "no chooser for the sacrifice of one bound object",
    )?;
    Ok(PlayerSacrificeActionNode {
        count: NumericExpression::from(1),
        object: ObjectQueryNode {
            predicate: super::ObjectPredicate::ObjectKind(super::ObjectKind::Permanent),
            controller: None,
            exclude_source: false,
        },
        explicit_choice: false,
        selection: PlayerSacrificeSelection::Referenced(reference),
    })
}

/// The same action tail with the verb form chosen by the subject's frame:
/// finite `sacrifices`, or the bare `sacrifice` after a causative `have`.
pub(in crate::oracle::canonical::automata) fn recognize_player_sacrifice_action_with_form(
    cursor: &mut OracleTokenCursor<'_>,
    verb_form: ActingSubject,
) -> MachineResult<PlayerSacrificeActionNode> {
    let action = recognize_sacrifice_action_with_form(cursor, verb_form, |cursor| {
        recognize_selected_sacrifice_operand(cursor, SacrificeOperandOwner::ActingPlayer)
    })?;
    finish_player_sacrifice(cursor, action.operand)
}

/// The chooser marker and selection of a sacrifice the acting player chooses
/// among its own permanents.
fn finish_player_sacrifice(
    cursor: &mut OracleTokenCursor<'_>,
    operand: SacrificeEffectNode,
) -> MachineResult<PlayerSacrificeActionNode> {
    cursor.enter("player-sacrifice.chooser");
    let explicit_choice = recognize_acting_player_choice_marker(cursor)?;
    // `sacrifices all QUERY they control`: no choice is made.
    if let SacrificeEffectNode::Every { object } = operand {
        cursor.enter("player-sacrifice.every");
        cursor.require(
            !explicit_choice,
            "no chooser for a sacrifice of every matching permanent",
        )?;
        return Ok(PlayerSacrificeActionNode {
            count: NumericExpression::from(0),
            object,
            explicit_choice,
            selection: PlayerSacrificeSelection::Every,
        });
    }
    let SacrificeEffectNode::Selected {
        mut object,
        count: SelectionCount::Exactly(count),
    } = operand
    else {
        return Err(cursor.fail("a selected sacrifice operand with a stated count"));
    };
    if explicit_choice {
        // `a creature of their choice with flying`: the shared postnominal
        // list of the operand continues after the chooser marker.
        cursor.enter("player-sacrifice.postnominal");
        let plural = !matches!(count, NumericExpression::Atom(NumericAtom::Integer(1)));
        object.predicate = continue_unrelated_predicate(
            cursor,
            ObjectQueryContext::ORDINARY,
            object.predicate,
            plural,
        )?;
    }
    cursor.enter("player-sacrifice.complete");
    Ok(PlayerSacrificeActionNode {
        count,
        object,
        explicit_choice,
        selection: PlayerSacrificeSelection::Chosen,
    })
}
