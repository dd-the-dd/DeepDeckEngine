//! Scoped and distributed damage shields (CR 615.1a, 614.9, 601.2d).
//!
//! A resolving prevention or redirection names its protected recipient and
//! its damage source either as one resolved object or player, or as:
//!
//! - a scope, the shared object query `{"kind": "permanents", "where",
//!   "controller"?, "ownership"?, "excludeSource"?}`, tested when the damage
//!   would be dealt (`creatures you control`, `attacking creatures without
//!   flying`); its player relations are fixed as the effect resolves;
//! - a population, one shield per member fixed as the effect resolves
//!   (`each creature you control` as `eachPermanent`, `each player`);
//! - `anyOf`, alternative members of one scope (`you and creatures you
//!   control`) or of one population.
//!
//! A recipient scope is stored on the shield as `recipient: {"scope":
//! SCOPE}` and a source scope as `sourceScope: SCOPE`, where `SCOPE` is
//! `{"players": [id], "permanentIds": [id], "objects": [SELECTOR]}` and a
//! `SELECTOR` is `{"where", "controllerIds"?, "ownerIds"?, "notOwnerIds"?,
//! "excludeId"?}`. A divided shield (`the next N damage ... divided as you
//! choose`) is one shield per declared target holding its announced share.
use super::*;

const PLAYER_POPULATIONS: &[&str] = &[
    "eachPlayer",
    "opponentsOf",
    "playersExcept",
    "filterPlayers",
];

/// A prevention party that is a scope or a population rather than one
/// resolved object or player.
pub(in crate::engine) fn is_scoped_shield_party(party: &Value) -> bool {
    matches!(
        value_kind(party),
        Some("permanents" | "eachPermanent" | "anyOf")
    ) || value_kind(party).is_some_and(|kind| PLAYER_POPULATIONS.contains(&kind))
}

/// One fixed party of a shield: the ability source, a declared or bound
/// object, or one player.
fn fixed_party_supported(party: &Value) -> bool {
    matches!(value_kind(party), Some("self" | "abilitySource"))
        || target_reference_supported(party)
        || player_reference_supported(party)
}

fn distributive(party: &Value) -> bool {
    match value_kind(party) {
        Some("eachPermanent") => true,
        Some("anyOf") => party["parties"]
            .as_array()
            .is_some_and(|members| members.iter().all(distributive)),
        kind => kind.is_some_and(|kind| PLAYER_POPULATIONS.contains(&kind)),
    }
}

/// Validation of a scoped or population party; `false` for every other
/// party, which the caller validates as a fixed one.
pub(in crate::engine) fn scoped_shield_party_supported(party: &Value) -> bool {
    match value_kind(party) {
        Some("permanents") => {
            permanent_filter_supported(&party["where"])
                && party
                    .get("controller")
                    .is_none_or(player_set_reference_supported)
                && party.get("ownership").is_none_or(|ownership| {
                    matches!(ownership.as_str(), Some("owned" | "notOwned"))
                })
                && party.get("excludeSource").is_none_or(Value::is_boolean)
        }
        Some("eachPermanent") => object_expression_supported(party),
        // Members are never nested, and either all per-member or all one
        // shared scope (`damage_prevention.rs` in the parser).
        Some("anyOf") => party["parties"].as_array().is_some_and(|members| {
            members.len() >= 2
                && members.iter().all(|member| {
                    value_kind(member) != Some("anyOf")
                        && (scoped_shield_party_supported(member) || fixed_party_supported(member))
                })
                && (members.iter().all(distributive) || !members.iter().any(distributive))
        }),
        Some(kind) if PLAYER_POPULATIONS.contains(&kind) => player_set_reference_supported(party),
        _ => false,
    }
}

/// True when a `preventDamage` effect has a scoped or population party; the
/// shield installer of this module owns it. A source is a scope only, and a
/// redirection's new recipient is never one (CR 614.9).
pub(in crate::engine) fn scoped_shield_effect(effect: &Value) -> bool {
    effect.get("recipient").is_some_and(is_scoped_shield_party)
        || effect.get("source").is_some_and(is_scoped_shield_party)
}

/// Validation of the parties of a scoped shield effect.
pub(in crate::engine) fn scoped_shield_effect_supported(effect: &Value) -> bool {
    effect.get("recipient").is_none_or(|recipient| {
        scoped_shield_party_supported(recipient) || fixed_party_supported(recipient)
    }) && effect.get("source").is_none_or(|source| {
        (value_kind(source) == Some("permanents") && scoped_shield_party_supported(source))
            || fixed_party_supported(source)
    }) && effect
        .get("redirectTo")
        .is_none_or(|party| !is_scoped_shield_party(party) && fixed_party_supported(party))
        && effect.get("recipientAlsoSource").is_none()
        && effect.get("divisionDecisionId").is_none()
}

/// A divided shield: `recipient` is the declared slot, `divisionDecisionId`
/// its announced shares (CR 601.2d).
pub(in crate::engine) fn divided_shield_effect_supported(effect: &Value) -> bool {
    effect["divisionDecisionId"].is_string()
        && matches!(
            value_kind(&effect["recipient"]),
            Some("chosenTarget" | "chosenTargets")
        )
        && effect["recipient"]["id"].is_string()
        && value_kind(&effect["amount"]) != Some("all")
        && effect.get("redirectTo").is_none()
        && effect.get("recipientAlsoSource").is_none()
        && effect.get("source").is_none_or(|source| {
            fixed_party_supported(source)
                || (value_kind(source) == Some("permanents")
                    && scoped_shield_party_supported(source))
        })
}

/// The recipient of a shield once its party is resolved.
enum ShieldRecipient {
    Any,
    Fixed(Value),
    Scope(Value),
}

impl GameEngine {
    /// The per-target shields of a divided shield: each declared target
    /// still legal receives its own shield holding its announced share; the
    /// division is not changed by an illegal target (CR 601.2d, 608.2b).
    pub(in crate::engine) fn divided_prevention_shields(
        &self,
        effect: &Value,
        stack_object: &StackObject,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<Value>, EngineError> {
        let targets_id = effect["recipient"]["id"]
            .as_str()
            .ok_or_else(|| EngineError::new("a divided shield names no target declaration"))?;
        let declared = decisions
            .get(targets_id)
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let shares = effect["divisionDecisionId"]
            .as_str()
            .and_then(|division| decisions.get(division))
            .and_then(Value::as_array)
            .ok_or_else(|| EngineError::new("a divided shield has no announced division"))?
            .iter()
            .map(Value::as_i64)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| EngineError::new("a divided shield share is not an integer"))?;
        if shares.len() != declared || shares.iter().any(|share| *share <= 0) {
            return Err(EngineError::new(
                "a divided shield needs one positive share per declared target",
            ));
        }
        let mut shields = Vec::new();
        for (index, share) in shares.into_iter().enumerate() {
            let key = if declared == 1 {
                targets_id.to_string()
            } else {
                format!("{targets_id}:{index}")
            };
            let legal = stack_object.targets.get(&key).is_some_and(|target| {
                self.target_is_legal_for_stack_object(&key, target, stack_object)
            });
            if !legal {
                continue;
            }
            let mut single = effect.clone();
            if let Some(object) = single.as_object_mut() {
                object.remove("divisionDecisionId");
            }
            single["recipient"] = json!({ "kind": "chosenTarget", "id": key });
            single["amount"] = json!(share);
            shields.push(single);
        }
        Ok(shields)
    }

    /// Installs the shields of a `preventDamage` with a scoped or population
    /// party (`scoped_shield_effect`).
    pub(in crate::engine) fn install_scoped_damage_shields(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if effect["noSource"].as_bool() == Some(true) {
            return Ok(());
        }
        let remaining = if value_kind(&effect["amount"]) == Some("all") {
            None
        } else {
            let amount = self
                .runtime_numeric_expression(&effect["amount"], stack_object, bindings, decisions)
                .unwrap_or(0);
            if amount <= 0 {
                return Ok(());
            }
            Some(amount)
        };
        // The source: one object, a scope, or the object chosen on
        // resolution (CR 609.7a); an unresolved fixed source makes no shield.
        let (source_id, source_scope) = match effect.get("source") {
            None => (effect["chosenSourceId"].clone(), Value::Null),
            Some(source) if value_kind(source) == Some("permanents") => (
                Value::Null,
                self.shield_scope(&[source], stack_object, bindings),
            ),
            Some(source) => match self.resolve_prevention_party(source, stack_object, bindings) {
                Some(TargetRef::Permanent { instance_id }) => (json!(instance_id), Value::Null),
                _ => return Ok(()),
            },
        };
        let redirect_to = match effect.get("redirectTo") {
            None => None,
            Some(party) => match self.fixed_shield_party(party, stack_object, bindings) {
                Some(party) => Some(party),
                None => return Ok(()),
            },
        };
        let recipients = match effect.get("recipient") {
            None => vec![ShieldRecipient::Any],
            Some(party) if distributive(party) => self
                .shield_population(party, stack_object, bindings, decisions)?
                .into_iter()
                .map(ShieldRecipient::Fixed)
                .collect(),
            Some(party) if is_scoped_shield_party(party) => {
                let members = match value_kind(party) {
                    Some("anyOf") => party["parties"]
                        .as_array()
                        .map(|members| members.iter().collect::<Vec<_>>())
                        .unwrap_or_default(),
                    _ => vec![party],
                };
                vec![ShieldRecipient::Scope(self.shield_scope(
                    &members,
                    stack_object,
                    bindings,
                ))]
            }
            Some(party) => match self.fixed_shield_party(party, stack_object, bindings) {
                Some(fixed) => vec![ShieldRecipient::Fixed(fixed)],
                None => return Ok(()),
            },
        };
        let combat_only = effect["combatOnly"].as_bool().unwrap_or(false);
        let next_time_only = effect["nextTimeOnly"].as_bool().unwrap_or(false);
        for recipient in recipients {
            let recipient = match recipient {
                ShieldRecipient::Any => Value::Null,
                ShieldRecipient::Fixed(fixed) => fixed,
                ShieldRecipient::Scope(scope) => json!({ "scope": scope }),
            };
            let shield_id = self.next_damage_shield_id();
            let mut shield = json!({
                "kind": if redirect_to.is_some() {
                    "damageRedirectionShield"
                } else {
                    "damagePreventionShield"
                },
                "shieldId": shield_id,
                "remaining": remaining,
                "combatOnly": combat_only,
                "recipient": recipient,
                "sourcePermanentId": source_id.clone(),
                "nextTimeOnly": next_time_only,
                "expiresAfterTurn": self.state.turn_number,
            });
            if !source_scope.is_null() {
                shield["sourceScope"] = source_scope.clone();
            }
            if let Some(redirect_to) = &redirect_to {
                shield["redirectTo"] = redirect_to.clone();
            }
            self.state.rule_modifiers.push(shield);
        }
        Ok(())
    }

    /// The next free id among prevention and redirection shields.
    fn next_damage_shield_id(&self) -> u64 {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some("damagePreventionShield" | "damageRedirectionShield")
                )
            })
            .filter_map(|modifier| modifier["shieldId"].as_u64())
            .max()
            .map_or(1, |id| id + 1)
    }

    /// One fixed party as a shield stores it.
    fn fixed_shield_party(
        &self,
        party: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<Value> {
        match self.resolve_prevention_party(party, stack_object, bindings)? {
            TargetRef::Player { player_id } => Some(json!({ "playerId": player_id })),
            TargetRef::Permanent { instance_id } => Some(json!({ "permanentId": instance_id })),
            _ => None,
        }
    }

    /// The members of a population party, each one shield's recipient.
    fn shield_population(
        &self,
        party: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<Value>, EngineError> {
        Ok(match value_kind(party) {
            Some("eachPermanent") => self
                .resolve_runtime_object_ids_checked(party, stack_object, bindings, decisions)?
                .into_iter()
                .map(|instance_id| json!({ "permanentId": instance_id }))
                .collect(),
            Some("anyOf") => {
                let mut members = Vec::new();
                for member in party["parties"].as_array().into_iter().flatten() {
                    members.extend(self.shield_population(
                        member,
                        stack_object,
                        bindings,
                        decisions,
                    )?);
                }
                members
            }
            _ => self
                .resolve_players(party, stack_object, bindings)
                .into_iter()
                .map(|player_id| json!({ "playerId": player_id }))
                .collect(),
        })
    }

    /// The scope of the given alternative parties, with their player
    /// relations fixed as the effect resolves.
    fn shield_scope(
        &self,
        members: &[&Value],
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        let mut players = Vec::new();
        let mut permanent_ids = Vec::new();
        let mut objects = Vec::new();
        for member in members {
            if value_kind(member) == Some("permanents") {
                let mut selector = json!({ "where": member["where"].clone() });
                if let Some(controller) = member.get("controller") {
                    selector["controllerIds"] =
                        json!(self.resolve_players(controller, stack_object, bindings));
                }
                match member["ownership"].as_str() {
                    Some("owned") => selector["ownerIds"] = json!([stack_object.controller]),
                    Some("notOwned") => selector["notOwnerIds"] = json!([stack_object.controller]),
                    _ => {}
                }
                if member["excludeSource"].as_bool() == Some(true) {
                    selector["excludeId"] = json!(stack_object.card.instance_id);
                }
                objects.push(selector);
                continue;
            }
            match self.resolve_prevention_party(member, stack_object, bindings) {
                Some(TargetRef::Player { player_id }) => players.push(player_id),
                Some(TargetRef::Permanent { instance_id }) => permanent_ids.push(instance_id),
                _ => {}
            }
        }
        json!({ "players": players, "permanentIds": permanent_ids, "objects": objects })
    }

    /// True when one selector of a scope admits the object (CR 615.1a):
    /// its player relations, its exclusion and its characteristics as the
    /// damage would be dealt. A permanent is read with its effective
    /// characteristics; a spell with its card's, controlled by its caster.
    fn shield_selector_matches(
        &self,
        selector: &Value,
        card: &CardInstance,
        controller: &str,
        permanent: bool,
    ) -> bool {
        let listed = |key: &str, id: &str| {
            selector
                .get(key)
                .and_then(Value::as_array)
                .is_none_or(|ids| ids.iter().any(|listed| listed.as_str() == Some(id)))
        };
        let excluded_owner = selector
            .get("notOwnerIds")
            .and_then(Value::as_array)
            .is_some_and(|ids| {
                ids.iter()
                    .any(|listed| listed.as_str() == Some(card.owner.as_str()))
            });
        listed("controllerIds", controller)
            && listed("ownerIds", card.owner.as_str())
            && !excluded_owner
            && selector["excludeId"].as_str() != Some(card.instance_id.as_str())
            && if permanent {
                self.permanent_matches_effective_filter(card, &selector["where"])
            } else {
                matches_card_filter(&card.definition, &selector["where"])
            }
    }

    fn shield_selectors_admit(
        &self,
        scope: &Value,
        card: &CardInstance,
        controller: &str,
        permanent: bool,
    ) -> bool {
        scope["objects"].as_array().is_some_and(|selectors| {
            selectors
                .iter()
                .any(|selector| self.shield_selector_matches(selector, card, controller, permanent))
        })
    }

    fn shield_scope_lists(scope: &Value, key: &str, id: &str) -> bool {
        scope[key]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|listed| listed.as_str() == Some(id)))
    }

    /// True when a stored scope contains the recipient of a damage event.
    pub(in crate::engine) fn shield_scope_admits_recipient(
        &self,
        scope: &Value,
        target: &TargetRef,
    ) -> bool {
        match target {
            TargetRef::Player { player_id } => {
                Self::shield_scope_lists(scope, "players", player_id)
            }
            TargetRef::Permanent { instance_id } => {
                Self::shield_scope_lists(scope, "permanentIds", instance_id)
                    || self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            self.shield_selectors_admit(
                                scope,
                                permanent,
                                &permanent.controller,
                                true,
                            )
                        },
                    )
            }
            _ => false,
        }
    }

    /// True when a stored scope contains the source of a damage event: a
    /// permanent, else a spell on the stack, else the source as it last
    /// existed (CR 608.2h, 609.7) from its identity-bound damage profile. A
    /// source with none of these is outside every scope, never a guessed match.
    pub(in crate::engine) fn shield_scope_admits_source(
        &self,
        scope: &Value,
        source: &str,
        source_snapshot: Option<&super::source_lki::ResolvedDamageSource>,
    ) -> bool {
        if Self::shield_scope_lists(scope, "permanentIds", source) {
            return true;
        }
        if let Some((player_index, card_index)) = self.permanent_position(source) {
            let permanent = &self.state.players[player_index].battlefield[card_index];
            return self.shield_selectors_admit(scope, permanent, &permanent.controller, true);
        }
        if let Some(spell) = self
            .state
            .stack
            .iter()
            .find(|spell| spell.card.instance_id == source)
        {
            return self.shield_selectors_admit(scope, &spell.card, &spell.controller, false);
        }
        source_snapshot.is_some_and(|profile| {
            profile.card.instance_id == source
                && self.shield_selectors_admit(
                    scope,
                    &profile.card,
                    &profile.properties.controller_id,
                    profile.last_known,
                )
        })
    }
}

#[cfg(test)]
#[path = "damage_shield_scope_tests.rs"]
mod damage_shield_scope_tests;
