//! Emblems and boons in the command zone (CR 114).
//!
//! `createEmblem` with `abilities` puts one rule object in the command zone
//! of the player who gets it (CR 114.1): that player owns and controls it
//! (CR 114.2) and its abilities function from the command zone (CR 114.4).
//! The object is kept in `rule_modifiers` (kind [`EMBLEM`]) as a card
//! instance whose definition holds the compiled abilities, with the player
//! as owner and controller, so every consumer reads it through the shared
//! sites, never through an emblem-specific copy of a rule:
//!
//! - a static rule (`activeWhile: inZone(self, command)`) is a static
//!   modifier site of the shared collector (`effect_created_rules.rs`);
//! - a triggered rule is published either by the created-trigger sites (the
//!   event families a created trigger observes, CR 603.7) or, for the step,
//!   draw and other card-zone families, as a command-zone trigger source
//!   (`command_zone_trigger_sources`). Each rule takes exactly one route, so
//!   one event never triggers it twice.
//!
//! An Alchemy boon is the same object. An `N-time` boon (`uses`) leaves the
//! command zone once its abilities have triggered N times; its triggered
//! rules must therefore take the created-trigger route, whose publication
//! counts each trigger. An activated rule has no command-zone activation
//! site yet and is refused, never left inert.
use super::*;
use crate::engine::static_modifier_site::BattlefieldStaticModifierSite;
use crate::engine::zone_of_function::{ZoneOfFunction, static_zone_of_function};

/// The command-zone rule object of one player.
pub(in crate::engine) const EMBLEM: &str = "commandZoneEmblem";

/// How the triggered rule of an emblem reaches its event's publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmblemTriggerRoute {
    /// A created-trigger publication site (`effect_created_rules.rs`).
    Created,
    /// A card-zone publication of the command-zone trigger sources.
    Command,
}

/// The rule offered to the created-trigger sites: the same rule without
/// its zone of function, which those sites do not read.
fn created_route_rule(rule: &Value) -> Value {
    let mut rule = rule.clone();
    if let Some(object) = rule.as_object_mut() {
        object.remove("triggerZone");
    }
    rule
}

fn emblem_trigger_route(rule: &Value) -> Option<EmblemTriggerRoute> {
    if rule["triggerZone"].as_str() != Some("command") {
        return None;
    }
    if crate::engine::effect_created_rules::created_trigger_event_published(&rule["event"])
        && triggered_rule_supported(&created_route_rule(rule))
    {
        return Some(EmblemTriggerRoute::Created);
    }
    (triggered_rule_supported(rule) && GameEngine::rule_metadata_active_off_battlefield(rule))
        .then_some(EmblemTriggerRoute::Command)
}

/// A static rule of an emblem: active while it is in the command zone, with
/// the static modifier vocabulary of permanents.
fn emblem_static_rule_supported(rule: &Value) -> bool {
    value_kind(rule) == Some("staticAbility")
        && static_zone_of_function(rule) == Some(ZoneOfFunction::Command)
        && rule.get("condition").is_none_or(condition_supported)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            !modifiers.is_empty() && modifiers.iter().all(battlefield_static_modifier_supported)
        })
}

/// Validation of a `createEmblem` with compiled abilities. A boon with a use
/// count needs every triggered rule on the counted route.
pub(in crate::engine) fn create_emblem_supported(effect: &Value) -> bool {
    let counted = effect.get("uses").is_some();
    let object_supported = match effect["object"].as_str() {
        Some("emblem") => !counted,
        Some("boon") => effect
            .get("uses")
            .is_none_or(|uses| uses.as_u64().is_some_and(|uses| uses > 0)),
        _ => false,
    };
    let fields_known = effect.as_object().is_some_and(|object| {
        object.keys().all(|key| {
            matches!(
                key.as_str(),
                "kind" | "player" | "object" | "abilities" | "uses"
            )
        })
    });
    object_supported
        && fields_known
        && player_reference_supported(&effect["player"])
        && effect["abilities"].as_array().is_some_and(|abilities| {
            !abilities.is_empty()
                && abilities.iter().all(|rule| match value_kind(rule) {
                    Some("staticAbility") => emblem_static_rule_supported(rule),
                    Some("triggeredAbility") => match emblem_trigger_route(rule) {
                        Some(EmblemTriggerRoute::Created) => true,
                        Some(EmblemTriggerRoute::Command) => !counted,
                        None => false,
                    },
                    _ => false,
                })
        })
        && (!counted
            || effect["abilities"].as_array().is_some_and(|abilities| {
                abilities
                    .iter()
                    .any(|rule| value_kind(rule) == Some("triggeredAbility"))
            }))
}

/// The emblem objects in the command zone, with their identifiers.
fn emblem_objects(state: &GameState) -> impl Iterator<Item = (u64, CardInstance)> + '_ {
    state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some(EMBLEM))
        .filter_map(|modifier| {
            let id = modifier["emblemId"].as_u64()?;
            let emblem = serde_json::from_value::<CardInstance>(modifier["emblem"].clone()).ok()?;
            Some((id, emblem))
        })
}

impl GameEngine {
    /// The players whose emblems still function: a player who left the
    /// game takes the objects they own with them (CR 800.4a).
    fn emblem_owner_in_game(&self, emblem: &CardInstance) -> bool {
        self.state
            .players
            .iter()
            .any(|player| player.id == emblem.owner && !player.has_lost)
    }

    /// Executes `createEmblem` with compiled abilities (CR 114.1-2).
    pub(in crate::engine) fn create_command_zone_emblem(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) {
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return;
        };
        let emblem_id = emblem_objects(&self.state)
            .map(|(id, _)| id)
            .max()
            .map_or(1, |id| id + 1);
        let boon = effect["object"].as_str() == Some("boon");
        let definition = CardDefinition {
            id: format!("emblem-{emblem_id}"),
            name: format!(
                "{} {}",
                stack_object.card.definition.name,
                if boon { "Boon" } else { "Emblem" }
            ),
            type_line: if boon { "Boon" } else { "Emblem" }.to_string(),
            is_commander: false,
            is_token: false,
            is_game_piece: true,
            is_sideboard: false,
            mana_cost: String::new(),
            power: None,
            toughness: None,
            rules: effect["abilities"].as_array().cloned().unwrap_or_default(),
        };
        let emblem = card_instance(&player_id, &definition, usize::MAX);
        let mut modifier = json!({
            "kind": EMBLEM,
            "emblemId": emblem_id,
            "playerId": player_id,
            "object": effect["object"].clone(),
            "emblem": emblem,
            "creatorCardInstanceId": stack_object.card.instance_id,
        });
        if let Some(uses) = effect["uses"].as_u64() {
            modifier["remainingUses"] = json!(uses);
        }
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "emblemCreated",
            Some(player_id),
            Some(stack_object.card.instance_id.clone()),
            modifier,
        );
    }

    /// The static modifier sites of the emblems' static rules (CR 114.4),
    /// read with the other static sites.
    pub(in crate::engine) fn emblem_static_modifier_sites(
        &self,
    ) -> Vec<BattlefieldStaticModifierSite> {
        let mut sites = Vec::new();
        for (_, emblem) in emblem_objects(&self.state) {
            if !self.emblem_owner_in_game(&emblem) {
                continue;
            }
            for (rule_index, rule) in emblem.definition.rules.iter().enumerate() {
                if value_kind(rule) != Some("staticAbility") {
                    continue;
                }
                for (modifier_index, modifier) in rule["modifiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    sites.push(BattlefieldStaticModifierSite {
                        source: emblem.clone(),
                        rule_index,
                        modifier_index,
                        modifier: modifier.clone(),
                        outer_rule_supported: emblem_static_rule_supported(rule),
                        outer_condition: rule.get("condition").cloned(),
                    });
                }
            }
        }
        sites
    }

    /// The emblems as command-zone trigger sources: each keeps only its
    /// triggered rules of the command route, so the card-zone publications
    /// never see a rule the created-trigger sites already publish.
    pub(in crate::engine) fn emblem_command_trigger_sources(&self) -> Vec<CardInstance> {
        emblem_objects(&self.state)
            .filter(|(_, emblem)| self.emblem_owner_in_game(emblem))
            .filter_map(|(_, mut emblem)| {
                emblem.definition.rules.retain(|rule| {
                    value_kind(rule) == Some("triggeredAbility")
                        && emblem_trigger_route(rule) == Some(EmblemTriggerRoute::Command)
                });
                (!emblem.definition.rules.is_empty()).then_some(emblem)
            })
            .collect()
    }

    /// The emblems' triggered rules of the created route, with the emblem
    /// that holds each, for the created-trigger publication sites.
    pub(in crate::engine) fn emblem_created_triggers(&self) -> Vec<(u64, CardInstance, Value)> {
        let mut triggers = Vec::new();
        for (id, emblem) in emblem_objects(&self.state) {
            if !self.emblem_owner_in_game(&emblem) {
                continue;
            }
            for rule in &emblem.definition.rules {
                if value_kind(rule) == Some("triggeredAbility")
                    && emblem_trigger_route(rule) == Some(EmblemTriggerRoute::Created)
                {
                    triggers.push((id, emblem.clone(), created_route_rule(rule)));
                }
            }
        }
        triggers
    }

    /// Counts one trigger of each listed emblem (one entry per trigger): a
    /// boon with a use count leaves the command zone once it is used up.
    pub(in crate::engine) fn record_emblem_triggers(&mut self, emblem_ids: &[u64]) {
        if emblem_ids.is_empty() {
            return;
        }
        let mut exhausted = Vec::new();
        for modifier in self
            .state
            .rule_modifiers
            .iter_mut()
            .filter(|modifier| value_kind(modifier) == Some(EMBLEM))
        {
            let Some(id) = modifier["emblemId"].as_u64() else {
                continue;
            };
            let Some(remaining) = modifier["remainingUses"].as_u64() else {
                continue;
            };
            let used = emblem_ids.iter().filter(|used| **used == id).count() as u64;
            let left = remaining.saturating_sub(used);
            modifier["remainingUses"] = json!(left);
            if left == 0 {
                exhausted.push(id);
            }
        }
        if exhausted.is_empty() {
            return;
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some(EMBLEM)
                || modifier["emblemId"]
                    .as_u64()
                    .is_none_or(|id| !exhausted.contains(&id))
        });
        for id in exhausted {
            self.record_event("boonUsedUp", None, None, json!({ "emblemId": id }));
        }
    }
}
