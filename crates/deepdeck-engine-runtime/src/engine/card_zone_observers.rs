//! Card-zone observers beyond the graveyard and the face-up command-zone
//! cards (CR 113.6): every publication routine that reads a graveyard card's
//! triggered rules reads these the same way, through one source list.
//!
//! - A card in exile whose printed triggered rule functions there (`if this
//!   card is suspended`, CR 113.6k, 702.62b). Its abilities are its owner's
//!   (CR 108.4a, 109.5).
//! - A commander in its owner's command zone whose rule functions from the
//!   command zone or the battlefield (eminence, CR 113.6, 903.3). On the
//!   battlefield it is a permanent the battlefield publication already
//!   reads; here only its command-zone incarnation is added.
//!
//! Step beginnings keep their own publication (`enqueue_step_triggers`),
//! which walks exiled and command-zone cards itself; this list is never
//! read there, so no step trigger is published twice.
use super::zone_of_function::{ZoneOfFunction, trigger_zone_of_function};
use super::*;

/// A printed rule of a commander in the command zone that functions there
/// as well as on the battlefield (eminence).
pub(super) fn command_zone_eminence_rule(rule: &Value) -> bool {
    value_kind(rule) == Some("triggeredAbility")
        && trigger_zone_of_function(rule) == ZoneOfFunction::CommandZoneOrBattlefield
        && triggered_rule_supported(rule)
        && GameEngine::rule_metadata_active_off_battlefield(rule)
}

impl GameEngine {
    /// Every card-zone trigger source of a non-step publication: the
    /// graveyard and face-up command-zone cards, exiled cards with a rule
    /// functioning in exile, and commanders with an eminence rule in the
    /// command zone, each with the engine name of the zone it is in.
    pub(super) fn card_zone_observer_sources(&self) -> Vec<(CardInstance, &'static str)> {
        let mut sources = self.graveyard_trigger_sources();
        sources.extend(self.exile_trigger_sources());
        sources.extend(self.eminence_trigger_sources());
        sources
    }

    /// Exiled cards of players still in the game with a printed triggered
    /// rule that functions in exile.
    fn exile_trigger_sources(&self) -> Vec<(CardInstance, &'static str)> {
        self.state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.exile.iter())
            .filter(|card| {
                card.definition
                    .printed_rules()
                    .iter()
                    .any(|rule| zone_of_function::card_zone_trigger_rule(rule, "exile"))
            })
            .map(|card| {
                let mut source = card.clone();
                source.controller = source.owner.clone();
                (source, "exile")
            })
            .collect()
    }

    /// Commanders in the command zones of players still in the game with an
    /// eminence triggered rule.
    fn eminence_trigger_sources(&self) -> Vec<(CardInstance, &'static str)> {
        self.state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.command_zone.iter())
            .filter(|card| {
                card.definition
                    .printed_rules()
                    .iter()
                    .any(command_zone_eminence_rule)
            })
            .map(|card| {
                let mut source = card.clone();
                source.controller = source.owner.clone();
                (source, "commandZone")
            })
            .collect()
    }
}
