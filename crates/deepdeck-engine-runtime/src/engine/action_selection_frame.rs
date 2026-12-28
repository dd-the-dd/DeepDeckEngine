//! The choices a player stated for one source object, applied while its
//! actions are generated.
//!
//! The generators stay the only authority on what is legal. They read here
//! which announced values are open, so a stated X is one value instead of
//! every payable one, and a declaration that contradicts the statement is
//! dropped before its costs are searched. With `first`, they stop at the
//! first action found: that one proves the statement legal.

use super::*;

struct Frame {
    /// The engine the statement is about: projected copies (the worlds a
    /// payment search visits) have other addresses and read nothing.
    engine: usize,
    /// The printed identity of the source, so that the mana abilities of
    /// other permanents read nothing either.
    definition_id: String,
    selection: ActionSelection,
    first: bool,
}

thread_local! {
    static FRAME: std::cell::RefCell<Option<Frame>> = const { std::cell::RefCell::new(None) };
}

/// Holds the statement while the actions of its source are generated.
pub(super) struct ActionSelectionFrame;

impl ActionSelectionFrame {
    pub(super) fn enter(
        engine: &GameEngine,
        source: &CardInstance,
        selection: &ActionSelection,
        first: bool,
    ) -> Self {
        FRAME.with(|frame| {
            *frame.borrow_mut() = Some(Frame {
                engine: std::ptr::from_ref(engine) as usize,
                definition_id: source.definition.id.clone(),
                selection: selection.clone(),
                first,
            });
        });
        Self
    }
}

impl Drop for ActionSelectionFrame {
    fn drop(&mut self) {
        FRAME.with(|frame| *frame.borrow_mut() = None);
    }
}

fn read<T>(
    engine: &GameEngine,
    definition_id: Option<&str>,
    open: T,
    stated: impl FnOnce(&Frame) -> T,
) -> T {
    FRAME.with(|frame| match frame.borrow().as_ref() {
        Some(frame)
            if frame.engine == std::ptr::from_ref(engine) as usize
                && definition_id.is_none_or(|id| id == frame.definition_id) =>
        {
            stated(frame)
        }
        _ => open,
    })
}

/// The number the player announced for `decision_id` of this card.
pub(super) fn stated_number(
    engine: &GameEngine,
    card: &CardDefinition,
    decision_id: &str,
) -> Option<i64> {
    read(engine, Some(&card.id), None, |frame| {
        frame.selection.number(decision_id)
    })
}

/// The values `minimum..=maximum` of `decision_id` the player left open.
pub(super) fn open_numbers(
    engine: &GameEngine,
    card: &CardDefinition,
    decision_id: &str,
    minimum: i32,
    maximum: i32,
) -> std::ops::RangeInclusive<i32> {
    match stated_number(engine, card, decision_id) {
        None => minimum..=maximum,
        Some(number) => match i32::try_from(number) {
            Ok(number) if (minimum..=maximum).contains(&number) => number..=number,
            // Empty: the rules do not allow the announced number.
            _ => maximum.saturating_add(1)..=maximum,
        },
    }
}

/// Whether the player left `modes` open.
pub(super) fn modes_open(engine: &GameEngine, card: &CardDefinition, modes: &Value) -> bool {
    read(engine, Some(&card.id), true, |frame| {
        frame.selection.allows_modes(modes)
    })
}

/// Whether a declaration, before its costs are looked at, can still be what
/// the player stated.
pub(super) fn declaration_open(
    engine: &GameEngine,
    decisions: &BTreeMap<String, Value>,
    targets: &BTreeMap<String, TargetRef>,
) -> bool {
    read(engine, None, true, |frame| {
        frame.selection.may_agree(decisions, targets)
    })
}

/// Whether `action` answers the statement, so that no other is needed.
pub(super) fn answered_by(engine: &GameEngine, action: Option<&LegalAction>) -> bool {
    read(engine, None, false, |frame| {
        frame.first && action.is_some_and(|action| frame.selection.agrees_with(action))
    })
}
