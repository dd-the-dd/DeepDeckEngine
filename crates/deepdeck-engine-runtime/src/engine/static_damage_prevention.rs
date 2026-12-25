//! Static damage prevention as one filter over the damage event (CR 615.1a).
//!
//! A `preventScopedDamage` modifier of an active static ability prevents a
//! damage event when every slot it states matches the event:
//!
//! - `damage`: `any`, `combat` or `noncombat` (CR 120.2);
//! - `recipients`: `{ "objects": SELECTOR }` (a permanent dealt the damage)
//!   or `{ "player": POPULATION }` (a player dealt the damage); absent, any
//!   recipient;
//! - `sources`: a static object selector the damage source satisfies;
//!   absent, any source.
//!
//! Selectors and populations are relative to the modifier's source and are
//! evaluated when the damage would be dealt, so a change of control or of
//! attachment changes the scope. A prevention never applies to damage that
//! can't be prevented; the caller checks that before asking.
//!
//! A `redirectScopedDamage` modifier (CR 614.9) states the same `recipients`
//! and a new recipient `to`: the source (`self`) or the permanent it is
//! attached to. Damage to a recipient in scope is dealt to that permanent
//! instead, unless it is already the recipient or has left the battlefield.
//!
//! Damage is also the subject of three other static rules:
//!
//! - `unpreventableDamage` (CR 615.12): damage of the stated kind from a
//!   source matching `sources` (absent, any source) can't be prevented;
//! - `damageLifeTotalFloor` (CR 614.1a): damage that would reduce the life
//!   total of a player of `player` below `floor` reduces it to `floor`
//!   instead. The damage itself is unchanged (lifelink and "damage dealt"
//!   triggers see the full amount); only the resulting life loss is
//!   bounded, and a life total already below the floor is not raised;
//! - `retainDamageDuringCleanup` (CR 514.2): damage marked on a permanent
//!   matching `objects` isn't removed when damage wears off.
use super::*;

pub(super) const UNPREVENTABLE_DAMAGE: &str = "unpreventableDamage";
pub(super) const DAMAGE_LIFE_TOTAL_FLOOR: &str = "damageLifeTotalFloor";
pub(super) const RETAIN_DAMAGE_DURING_CLEANUP: &str = "retainDamageDuringCleanup";
/// The marker of a resolving damage action whose damage can't be prevented
/// (`dealDamage.cantBePrevented`, CR 615.12). It exists only while that
/// action deals its damage.
const RESOLVING_UNPREVENTABLE_DAMAGE: &str = "resolvingUnpreventableDamage";

/// Validation of the modifier this module owns. `None` leaves any other
/// modifier to the battlefield modifier validator.
pub(super) fn modifier_supported(modifier: &Value) -> Option<bool> {
    if value_kind(modifier) == Some("redirectScopedDamage") {
        return Some(redirection_supported(modifier));
    }
    if value_kind(modifier) == Some(UNPREVENTABLE_DAMAGE) {
        return Some(
            matches!(
                modifier["damage"].as_str(),
                Some("any" | "combat" | "noncombat")
            ) && modifier
                .get("sources")
                .is_none_or(static_object_selector_supported),
        );
    }
    if value_kind(modifier) == Some(DAMAGE_LIFE_TOTAL_FLOOR) {
        return Some(
            modifier.get("player").is_some_and(|player| {
                super::player_static_modifiers::static_player_population_supported(player)
            }) && integer_value(&modifier["floor"]).is_some_and(|floor| floor >= 1),
        );
    }
    if value_kind(modifier) == Some(RETAIN_DAMAGE_DURING_CLEANUP) {
        return Some(
            modifier
                .get("objects")
                .is_some_and(static_object_selector_supported),
        );
    }
    if value_kind(modifier) != Some("preventScopedDamage") {
        return None;
    }
    let damage = matches!(
        modifier["damage"].as_str(),
        Some("any" | "combat" | "noncombat")
    );
    let recipients = modifier.get("recipients").is_none_or(recipients_supported);
    let sources = modifier
        .get("sources")
        .is_none_or(static_object_selector_supported);
    // An unscoped filter would prevent all damage; no printed static says so
    // without a recipient or a source.
    let scoped = modifier.get("recipients").is_some() || modifier.get("sources").is_some();
    Some(damage && recipients && sources && scoped)
}

fn recipients_supported(recipients: &Value) -> bool {
    match (recipients.get("objects"), recipients.get("player")) {
        (Some(objects), None) => static_object_selector_supported(objects),
        (None, Some(player)) => {
            super::player_static_modifiers::static_player_population_supported(player)
        }
        _ => false,
    }
}

/// `redirectScopedDamage` (CR 614.9): a stated recipient scope, and the
/// new recipient is the modifier's source or the permanent it is attached
/// to.
fn redirection_supported(modifier: &Value) -> bool {
    modifier.get("recipients").is_some_and(recipients_supported)
        && match value_kind(&modifier["to"]) {
            Some("self") => true,
            Some("attachedPermanent") => value_kind(&modifier["to"]["attachment"]) == Some("self"),
            _ => false,
        }
}

fn damage_kind_matches(modifier: &Value, combat: bool) -> bool {
    match modifier["damage"].as_str() {
        Some("combat") => combat,
        Some("noncombat") => !combat,
        _ => true,
    }
}

impl GameEngine {
    fn scoped_prevention_recipient_matches(
        &self,
        owner: &CardInstance,
        modifier: &Value,
        target: &TargetRef,
    ) -> bool {
        let Some(recipients) = modifier.get("recipients") else {
            return true;
        };
        match target {
            TargetRef::Player { player_id } => recipients.get("player").is_some_and(|population| {
                self.static_population_includes(owner, population, player_id)
            }),
            TargetRef::Permanent { instance_id } => {
                recipients.get("objects").is_some_and(|objects| {
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            Self::static_selector_matches(
                                owner,
                                objects,
                                &self.state.players[player_index].battlefield[card_index],
                            )
                        },
                    )
                })
            }
            _ => false,
        }
    }

    /// The event identities of a damage event a static scoped prevention
    /// prevents (CR 615.1a), or `None` when no active filter matches it.
    /// `source_card` is the damage source as it exists (or last existed);
    /// a filter with a source slot never matches an unknown source.
    pub(super) fn scoped_static_prevention_event_ids(
        &self,
        target: &TargetRef,
        source: &str,
        source_card: Option<&CardInstance>,
        combat: bool,
    ) -> Option<(Option<String>, Option<String>)> {
        let prevented =
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(owner, modifier)| {
                    value_kind(modifier) == Some("preventScopedDamage")
                        && damage_kind_matches(modifier, combat)
                        && self.scoped_prevention_recipient_matches(owner, modifier, target)
                        && modifier.get("sources").is_none_or(|sources| {
                            source_card.is_some_and(|card| {
                                Self::static_selector_matches(owner, sources, card)
                            })
                        })
                });
        if !prevented {
            return None;
        }
        Some(match target {
            TargetRef::Player { player_id } => (Some(player_id.clone()), Some(source.to_string())),
            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                (None, Some(instance_id.clone()))
            }
            TargetRef::StackObject { .. } => (None, None),
        })
    }
}

impl GameEngine {
    /// The permanent an active `redirectScopedDamage` deals this damage to
    /// instead (CR 614.9): the first filter whose recipient scope contains
    /// the damage recipient and whose new recipient is a permanent on the
    /// battlefield other than that recipient.
    pub(super) fn scoped_static_redirection(&self, target: &TargetRef) -> Option<String> {
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("redirectScopedDamage"))
            .find_map(|(owner, modifier)| {
                if !self.scoped_prevention_recipient_matches(owner, modifier, target) {
                    return None;
                }
                let to = match value_kind(&modifier["to"]) {
                    Some("self") => owner.instance_id.clone(),
                    Some("attachedPermanent") => owner.attached_to.clone()?,
                    _ => return None,
                };
                self.permanent_position(&to)?;
                let redirected = TargetRef::Permanent {
                    instance_id: to.clone(),
                };
                (redirected != *target).then_some(to)
            })
    }
}

impl GameEngine {
    /// Whether an active `unpreventableDamage` filter makes this damage
    /// unpreventable (CR 615.12). `combat` is `None` where the caller has no
    /// damage kind; only a filter over every kind then applies. A filter
    /// with a source slot never matches an unknown source.
    pub(super) fn scoped_damage_cannot_be_prevented(
        &self,
        source_card: Option<&CardInstance>,
        combat: Option<bool>,
    ) -> bool {
        self.resolving_damage_cannot_be_prevented()
            || self.scoped_static_damage_cannot_be_prevented(source_card, combat)
    }

    /// Runs one damage action whose damage can't be prevented (CR 615.12):
    /// every damage event it deals, and no other, ignores prevention.
    pub(super) fn with_unpreventable_damage<T>(
        &mut self,
        unpreventable: bool,
        action: impl FnOnce(&mut Self) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        if !unpreventable {
            return action(self);
        }
        self.state
            .rule_modifiers
            .push(json!({"kind": RESOLVING_UNPREVENTABLE_DAMAGE}));
        let result = action(self);
        if let Some(index) = self
            .state
            .rule_modifiers
            .iter()
            .rposition(|modifier| value_kind(modifier) == Some(RESOLVING_UNPREVENTABLE_DAMAGE))
        {
            self.state.rule_modifiers.remove(index);
        }
        result
    }

    fn resolving_damage_cannot_be_prevented(&self) -> bool {
        self.state
            .rule_modifiers
            .iter()
            .any(|modifier| value_kind(modifier) == Some(RESOLVING_UNPREVENTABLE_DAMAGE))
    }

    fn scoped_static_damage_cannot_be_prevented(
        &self,
        source_card: Option<&CardInstance>,
        combat: Option<bool>,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(owner, modifier)| {
                value_kind(modifier) == Some(UNPREVENTABLE_DAMAGE)
                    && match combat {
                        Some(combat) => damage_kind_matches(modifier, combat),
                        None => modifier["damage"].as_str() == Some("any"),
                    }
                    && modifier.get("sources").is_none_or(|sources| {
                        source_card
                            .is_some_and(|card| Self::static_selector_matches(owner, sources, card))
                    })
            })
    }

    /// The life total of a player after `amount` damage results in life
    /// loss (CR 120.3a), bounded by the highest active `damageLifeTotalFloor`
    /// for that player (CR 614.1a). A total already below the floor is only
    /// kept, never raised.
    pub(super) fn life_after_damage(
        &self,
        player_id: &str,
        life_before: i32,
        amount: i32,
    ) -> Result<i32, EngineError> {
        let after = life_before
            .checked_sub(amount)
            .ok_or_else(|| EngineError::new("damage life overflow"))?;
        let floor = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(owner, modifier)| {
                value_kind(modifier) == Some(DAMAGE_LIFE_TOTAL_FLOOR)
                    && self.static_population_includes(owner, &modifier["player"], player_id)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["floor"]))
            .max();
        Ok(match floor {
            Some(floor) if amount > 0 => after.max(floor.min(life_before)),
            _ => after,
        })
    }

    /// The battlefield permanents whose marked damage stays when damage
    /// wears off (CR 514.2).
    pub(super) fn damage_retaining_permanents(&self) -> BTreeSet<String> {
        let modifiers = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some(RETAIN_DAMAGE_DURING_CLEANUP))
            .collect::<Vec<_>>();
        if modifiers.is_empty() {
            return BTreeSet::new();
        }
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                modifiers.iter().any(|(owner, modifier)| {
                    Self::static_selector_matches(owner, &modifier["objects"], permanent)
                })
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect()
    }
}

#[cfg(test)]
#[path = "static_damage_prevention_tests.rs"]
mod tests;
