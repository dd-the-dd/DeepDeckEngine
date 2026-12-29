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
    /// other permanents read nothing either; `None` for any source.
    definition_id: Option<String>,
    /// The source object; `None` for any.
    source: Option<String>,
    selection: ActionSelection,
    first: bool,
    /// Whether an open number is tried at its lowest value only: the cheapest
    /// proof, without the search for the highest number the player can pay.
    lowest: bool,
    /// The numbers that left others untried.
    untried: std::cell::RefCell<UntriedNumbers>,
    /// Whether mana abilities are wanted.
    mana: bool,
    /// Whether only the existence of an action matters, not which is found.
    any_way: bool,
}

/// By decision, the lowest value and the highest one the card itself allows.
pub(super) type UntriedNumbers = BTreeMap<String, (i64, Option<i64>)>;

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
        lowest: bool,
    ) -> Self {
        FRAME.with(|frame| {
            *frame.borrow_mut() = Some(Frame {
                engine: std::ptr::from_ref(engine) as usize,
                any_way: false,
                definition_id: Some(source.definition.id.clone()),
                source: Some(source.instance_id.clone()),
                selection: selection.clone(),
                first,
                lowest,
                untried: std::cell::RefCell::default(),
                mana: true,
            });
        });
        Self
    }

    /// Stops the generators at the first action, whatever its source: the
    /// proof that the player has something to do.
    pub(super) fn enter_any(engine: &GameEngine, lowest: bool) -> Self {
        FRAME.with(|frame| {
            *frame.borrow_mut() = Some(Frame {
                engine: std::ptr::from_ref(engine) as usize,
                any_way: true,
                definition_id: None,
                source: None,
                selection: ActionSelection::default(),
                first: true,
                lowest,
                untried: std::cell::RefCell::default(),
                mana: true,
            });
        });
        Self
    }

    /// Leaves mana abilities out: the source must do something else.
    pub(super) fn without_mana(self) -> Self {
        FRAME.with(|frame| {
            if let Some(frame) = frame.borrow_mut().as_mut() {
                frame.mana = false;
            }
        });
        self
    }

    /// The action found only proves that there is one: the generators may try
    /// the ways that are the least work to check first.
    pub(super) fn any_way(self) -> Self {
        FRAME.with(|frame| {
            if let Some(frame) = frame.borrow_mut().as_mut() {
                frame.any_way = true;
            }
        });
        self
    }

    /// The numbers of which only the lowest was tried.
    pub(super) fn untried(&self) -> UntriedNumbers {
        FRAME.with(|frame| {
            frame
                .borrow()
                .as_ref()
                .map(|frame| frame.untried.borrow().clone())
                .unwrap_or_default()
        })
    }
}

impl Drop for ActionSelectionFrame {
    fn drop(&mut self) {
        FRAME.with(|frame| *frame.borrow_mut() = None);
    }
}

/// How a cost is paid is no part of what the player stated: while one is
/// held, no statement is read, so that a payment found for one statement
/// holds for any other in the same state.
pub(super) struct NoStatement(Option<Frame>);

impl NoStatement {
    pub(super) fn enter() -> Self {
        Self(FRAME.with(|frame| frame.borrow_mut().take()))
    }

    /// Whether the statement put aside only asks for a proof that some action
    /// of `engine` exists (`ActionSelectionFrame::any_way`).
    pub(super) fn any_way_proves(&self, engine: &GameEngine) -> bool {
        self.0.as_ref().is_some_and(|frame| {
            frame.engine == std::ptr::from_ref(engine) as usize && frame.first && frame.any_way
        })
    }
}

impl Drop for NoStatement {
    fn drop(&mut self) {
        let suspended = self.0.take();
        FRAME.with(|frame| *frame.borrow_mut() = suspended);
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
                && definition_id.is_none_or(|id| Some(id) == frame.definition_id.as_deref()) =>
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

/// Whether the numbers of `decision_id` are tried without looking for the
/// highest one the player can pay: the lowest is enough for now.
pub(super) fn lowest_number(engine: &GameEngine, decision_id: &str) -> bool {
    read(engine, None, false, |frame| {
        frame.lowest && frame.selection.number(decision_id).is_none()
    })
}

/// Records that `decision_id` was tried at `lowest` only.
pub(super) fn leave_untried(
    engine: &GameEngine,
    decision_id: &str,
    lowest: i64,
    highest: Option<i64>,
) {
    read(engine, None, (), |frame| {
        frame
            .untried
            .borrow_mut()
            .entry(decision_id.to_string())
            .or_insert((lowest, highest));
    });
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
        None if minimum < maximum && lowest_number(engine, decision_id) => {
            let highest = (maximum != i32::MAX).then_some(i64::from(maximum));
            leave_untried(engine, decision_id, i64::from(minimum), highest);
            minimum..=minimum
        }
        None => minimum..=maximum,
        Some(number) => match i32::try_from(number) {
            Ok(number) if (minimum..=maximum).contains(&number) => number..=number,
            // Empty: the rules do not allow the announced number.
            _ => maximum.saturating_add(1)..=maximum,
        },
    }
}

/// Whether this permanent's mana abilities are wanted: another object's are
/// not, and they never prove that a player has something to do.
pub(super) fn mana_source_open(engine: &GameEngine, permanent: &CardInstance) -> bool {
    read(engine, None, true, |frame| {
        frame.mana && frame.source.as_ref() == Some(&permanent.instance_id)
    })
}

/// Whether the actions of this object are wanted: any object's, unless the
/// statement names its source.
pub(super) fn source_open(engine: &GameEngine, instance_id: &str) -> bool {
    read(engine, None, true, |frame| {
        frame
            .source
            .as_deref()
            .is_none_or(|source| source == instance_id)
    })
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

/// Whether the first action found is only a proof, whichever it is.
pub(super) fn any_way_proves(engine: &GameEngine) -> bool {
    read(engine, None, false, |frame| frame.first && frame.any_way)
}

/// Whether `action` answers the statement, so that no other is needed.
pub(super) fn answered_by(engine: &GameEngine, action: Option<&LegalAction>) -> bool {
    read(engine, None, false, |frame| {
        frame.first
            && action.is_some_and(|action| frame.mana || !is_mana_ability(action))
            && action.is_some_and(|action| {
                // Another object with the same name proves nothing.
                frame.source.as_ref().map_or_else(
                    || !is_mana_ability(action),
                    |source| action.card_instance_id.as_ref() == Some(source),
                ) && frame.selection.agrees_with(action)
            })
    })
}

pub(super) fn is_mana_ability(action: &LegalAction) -> bool {
    action.decisions.get("manaAbility") == Some(&Value::Bool(true))
}
