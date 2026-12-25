use super::{GameEngine, StackObject, matches_card_filter, stack_object_is_spell, value_kind};

impl GameEngine {
    /// Evaluates counter prohibitions at the moment an object would be countered.
    ///
    /// The cast-time protection flag belongs to this stack object. Continuous battlefield
    /// effects are deliberately re-evaluated here so a source entering or
    /// leaving after the spell was cast immediately changes the result.
    pub(super) fn stack_object_cant_be_countered(&self, object: &StackObject) -> bool {
        object.cant_be_countered
            // `Target spell can't be countered this turn` (CR 701.6).
            || self.stack_object_counter_prohibited(object)
            || self.shared_battlefield_static_modifiers().iter().any(
                |(source, modifier)| match value_kind(modifier) {
                    Some("allStackObjectsCantBeCountered") => true,
                    Some("cantBeCountered") if stack_object_is_spell(object) => {
                        let selector = &modifier["objects"];
                        value_kind(selector) == Some("spells")
                            && selector.get("controller").is_none_or(|controller| {
                                self.event_player_reference_matches(
                                    controller,
                                    source,
                                    &object.controller,
                                )
                            })
                            && selector.get("where").is_none_or(|filter| {
                                matches_card_filter(&object.card.definition, filter)
                            })
                    }
                    // `Spells and abilities can't be countered`: every
                    // activated or triggered ability on the stack of a
                    // controller the selector admits (CR 113.7a, 701.6a).
                    Some("cantBeCountered") if !stack_object_is_spell(object) => {
                        let selector = &modifier["objects"];
                        value_kind(selector) == Some("stackAbilities")
                            && selector.get("controller").is_none_or(|controller| {
                                self.event_player_reference_matches(
                                    controller,
                                    source,
                                    &object.controller,
                                )
                            })
                    }
                    _ => false,
                },
            )
    }
}

/// Copiable protection comes from the copied rules text. A cast-time effect,
/// including one caused by mana actually spent, belongs to the original only.
pub(super) fn copiable_stack_counter_protection(original: &StackObject) -> bool {
    stack_object_is_spell(original) && super::spell_cant_be_countered(&original.card.definition)
}

#[cfg(test)]
#[path = "counter_protection_copy_tests.rs"]
mod copy_tests;
