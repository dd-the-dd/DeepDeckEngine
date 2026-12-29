//! `can't be turned face up` (CR 101.2, 708.7): the static modifier
//! `{ kind: prohibitTurnFaceUp, objects, condition? }` stops the special
//! action (CR 116.2b) and an effect that turns the permanent face up. The
//! permanent stays face down; nothing is revealed and no ability triggers.
use super::*;

pub(super) const PROHIBIT_TURN_FACE_UP: &str = "prohibitTurnFaceUp";

pub(super) fn modifier_supported(modifier: &Value) -> bool {
    static_object_selector_supported(&modifier["objects"])
        && modifier.get("condition").is_none_or(condition_supported)
}

impl GameEngine {
    pub(super) fn face_up_prohibited(&self, permanent: &CardInstance) -> bool {
        self.static_modifier_applies_to(PROHIBIT_TURN_FACE_UP, permanent)
    }
}
