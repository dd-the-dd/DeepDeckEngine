//! Rules a resolving spell or ability creates (CR 603.7, 611.2).
//!
//! Two kinds of created rules live here, each stored in `rule_modifiers`
//! with the creating ability's source and controller and an explicit
//! lifetime:
//!
//! - A created triggered ability (`installCreatedTrigger`, CR 603.7): its
//!   event is the same event pattern a printed trigger has and is matched by
//!   the same family matchers (zone change, combat, cast). Its source is the
//!   source of the ability that created it and its controller that
//!   ability's controller (CR 603.7d-e). `oneShot` is consumed by its first
//!   occurrence (CR 603.7c); otherwise it triggers each time until it ends.
//! - A created continuous effect over static rule modifiers
//!   (`installTemporaryStaticModifiers`, CR 611.2a): the modifiers are the
//!   static modifier vocabulary of permanents, applied from the created
//!   source while the effect lasts. Every static rule consumer reads them
//!   through the one static modifier site collector.
//!
//! Lifetimes: `untilEndOfCurrentTurn` (CR 514.2), `untilNextTurn` of a
//! player (CR 611.2b), `untilEndOfNextTurn` of a player (through the cleanup
//! step of that player's next turn, CR 514.2) and `restOfGame`.
use super::*;

use super::cast_events::{CastEventRecord, CastSubject};
use super::damage_events::{DamageEventRecord, DamageGroup};
use super::event_model::{CombatEventRecord, PublicationGroup};
use super::static_modifier_site::BattlefieldStaticModifierSite;
use super::trigger_multiplicity::{CapturedOccurrence, TriggerOrigin};
use super::zone_change_events::{ZoneChangeGroup, ZoneChangeRecord};

/// A created triggered ability waiting for its event.
const CREATED_TRIGGER: &str = "effectCreatedTrigger";
/// The capture binding of the object a created trigger follows: its event
/// is observed with that object in the subject role, while it is the same
/// object (CR 603.7c, 400.7).
const FOLLOWED_OBJECT: &str = "followedObject";

/// The rule field naming the only objects whose event a created trigger
/// observes, each with its incarnation (`dealt damage this way`, CR 608.2c,
/// 400.7).
const EVENT_OBJECTS: &str = "eventObjects";

/// The rule object a created-trigger site matched: a created trigger, or
/// the triggered rule of an emblem in the command zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CreatedTriggerKey {
    Created(u64),
    Emblem(u64),
}
/// A created continuous effect made of static rule modifiers.
const CREATED_STATIC_MODIFIERS: &str = "effectCreatedStaticModifiers";
/// The rule field holding what the created trigger captured when it was
/// created; merged into each occurrence's decisions.
const CREATED_DECISIONS: &str = "createdTriggerDecisions";
/// A lasting untap restriction tied to a watched state of its source
/// (CR 611.2b): `for as long as SOURCE remains tapped | on the battlefield`.
const SOURCE_STATE_UNTAP_RESTRICTION: &str = "doesNotUntapWhileSourceState";
/// The player whose next untap step a `skipNextUntap` restriction names.
const UNTAP_STEP_PLAYER: &str = "untapStepPlayerId";
/// A control change lasting while its source holds a state (CR 611.2b).
const SOURCE_STATE_CONTROL: &str = "controlWhileSourceState";
/// The field of a source-state control change whose window is conjoined
/// with `you control SOURCE` (CR 611.2b).
const SOURCE_CONTROLLED_FIELD: &str = "whileSourceControlled";

/// The watched source state of a `whileSource...` window.
fn source_state_name(window: &str) -> &'static str {
    if window == "whileSourceTapped" {
        "tapped"
    } else {
        "onBattlefield"
    }
}

pub(super) fn lifetime_supported(duration: &Value) -> bool {
    match value_kind(duration) {
        Some("untilEndOfCurrentTurn" | "restOfGame") => true,
        Some("untilNextTurn" | "untilEndOfNextTurn") => {
            player_reference_supported(&duration["player"])
        }
        // `during that turn` (CR 500.7): the extra turn an earlier action of
        // the same program created (`extra_turn.rs`).
        Some("duringCreatedTurn") => {
            super::extra_turn::created_turn_reference_supported(&duration["turn"])
        }
        _ => false,
    }
}

/// The publication groups whose sites hand events to created triggers.
fn zone_change_variant_published(event: &Value) -> bool {
    super::zone_change_events::zone_change_pattern(event)
        .and_then(Result::ok)
        .is_some_and(|pattern| pattern.group == ZoneChangeGroup::Death)
}

fn combat_variant_published(event: &Value) -> bool {
    super::event_model::combat_event_pattern(event)
        .and_then(Result::ok)
        .is_some_and(|pattern| {
            matches!(
                pattern.group,
                PublicationGroup::AttackControlled
                    | PublicationGroup::AttackSource
                    | PublicationGroup::AttackerBlocked
            )
        })
}

/// Combat damage to a player, or damage dealt to the observing permanent
/// (`whenever that creature is dealt damage`), one occurrence per damage
/// record (`one or more` batches are published by their aggregating sites
/// only).
fn damage_variant_published(event: &Value) -> bool {
    super::damage_events::damage_event_pattern(event)
        .and_then(Result::ok)
        .is_some_and(|pattern| {
            matches!(
                pattern.group,
                DamageGroup::CombatToPlayer | DamageGroup::RecipientSelf
            ) && !pattern.aggregated()
        })
}

fn cast_variant_published(event: &Value) -> bool {
    value_kind(event) == Some("spellCast")
        && super::cast_events::cast_subject(event) == CastSubject::AnySpell
}

/// Every alternative of a created trigger's event must reach a publication
/// site that offers it to created triggers; another event is unsupported,
/// never silently inert.
pub(super) fn created_trigger_event_published(event: &Value) -> bool {
    triggered_event_variants(event).iter().all(|variant| {
        zone_change_variant_published(variant)
            || combat_variant_published(variant)
            || damage_variant_published(variant)
            || cast_variant_published(variant)
            || super::created_trigger_matchers::created_variant_published(variant)
            || super::created_trigger_sites::created_site_variant_published(variant)
    })
}

/// The triggered rule a created trigger installs, before its captures.
fn created_rule(effect: &Value, effects: Value) -> Value {
    let mut rule = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": effect["event"].clone(),
        "effects": effects,
    });
    if let Some(condition) = effect.get("eventCondition") {
        rule["eventCondition"] = condition.clone();
    }
    // The targets the created trigger's own actions declare are chosen when
    // it is put on the stack (CR 603.3d), like a printed trigger's.
    if let Some(declaration) = effect.get("declaration") {
        rule["declaration"] = declaration.clone();
    }
    if let Some(followed) = effect.get(FOLLOWED_OBJECT) {
        rule[FOLLOWED_OBJECT] = followed.clone();
    }
    rule
}

/// `eventObjects: damagedThisResolution`: the permanents the creating
/// object dealt damage to. Only the zone-change site compares an occurrence
/// with them.
fn event_objects_supported(effect: &Value) -> bool {
    effect.get(EVENT_OBJECTS).is_none_or(|objects| {
        value_kind(objects) == Some("damagedThisResolution")
            && triggered_event_variants(&effect["event"])
                .iter()
                .all(|variant| zone_change_variant_published(variant))
    })
}

/// Whether `object` is one of the objects a created trigger's event is
/// limited to, as the same incarnation.
fn event_object_admitted(rule: &Value, object: &CardInstance) -> bool {
    rule.get(EVENT_OBJECTS)
        .and_then(Value::as_object)
        .is_none_or(|objects| {
            objects
                .get(&object.instance_id)
                .and_then(Value::as_str)
                .is_some_and(|identity| GameEngine::tracked_zone_identity(object) == Some(identity))
        })
}

/// The followed object of a created trigger is one captured single object.
fn followed_object_captured(effect: &Value) -> bool {
    effect[FOLLOWED_OBJECT].as_str().is_some_and(|binding| {
        effect["captureReferences"]
            .as_array()
            .is_some_and(|captures| {
                captures.iter().any(|capture| {
                    capture["binding"].as_str() == Some(binding)
                        && matches!(
                            value_kind(&capture["reference"]),
                            Some(
                                "chosenTarget"
                                    | "chosenObject"
                                    | "triggeringPermanent"
                                    | "observedEventObject"
                            )
                        )
                })
            })
    })
}

/// The lifetime of a created trigger: a stated one, or no stated duration
/// (CR 603.7c), which a trigger over a followed object keeps while that
/// object is the same object and a `when` trigger keeps until it triggers.
fn created_trigger_lifetime_supported(effect: &Value) -> bool {
    let duration = &effect["duration"];
    effect
        .get(FOLLOWED_OBJECT)
        .is_none_or(|_| followed_object_captured(effect))
        && match value_kind(duration) {
            Some("whileFollowedObject") => effect.get(FOLLOWED_OBJECT).is_some(),
            Some("untilNextUpkeep") => player_reference_supported(&duration["player"]),
            Some("untilTriggered") => effect["oneShot"] == json!(true),
            // A repeating trigger for the rest of the game only when its
            // event occurs at most once for each caster: their ordinal spell
            // of the game (`when each opponent casts their first spell of
            // the game`, CR 603.7c).
            Some("restOfGame") => {
                effect["oneShot"] == json!(false) && once_per_caster_game_event(&effect["event"])
            }
            _ => lifetime_supported(duration),
        }
}

/// A cast pattern whose caster's ordinal spell of the game is observed: it
/// occurs at most once for each caster.
fn once_per_caster_game_event(event: &Value) -> bool {
    value_kind(event) == Some("spellCast")
        && event["spellCastOrdinalPeriod"].as_str() == Some("game")
        && integer_value(&event["spellCastOrdinal"]).is_some_and(|ordinal| ordinal > 0)
        && event["spellCastOrdinalScope"].as_str() != Some("turn")
}

/// A temporary static modifier: the battlefield static vocabulary, or the
/// game rule that damage can't be prevented (CR 615.12).
fn temporary_static_modifier_supported(modifier: &Value) -> bool {
    if let Some(supported) = super::remaining_casts::remaining_cast_limit_supported(modifier) {
        return supported;
    }
    (value_kind(modifier) == Some("eccStaticAbility")
        && modifier["ability"].as_str() == Some("damageCannotBePrevented"))
        || (value_kind(modifier) != Some("eccStaticAbility")
            && battlefield_static_modifier_supported(modifier))
}

/// Validation of the created-rule effects this module executes.
pub(super) fn created_rule_effect_supported(effect: &Value) -> Option<bool> {
    match value_kind(effect) {
        Some("installCreatedTrigger") => Some(
            player_reference_supported(&effect["controller"])
                && effect["oneShot"].is_boolean()
                && created_trigger_lifetime_supported(effect)
                && created_trigger_event_published(&effect["event"])
                && triggered_rule_supported(&created_rule(
                    effect,
                    super::captured_binding::captured_program(effect).into_owned(),
                ))
                && declaration_shape_supported(effect)
                && event_objects_supported(effect)
                && effect
                    .get("captureReferences")
                    .is_none_or(super::captured_binding::captured_references_supported),
        ),
        Some("installTemporaryStaticModifiers") => Some(
            lifetime_supported(&effect["duration"])
                && effect["modifiers"].as_array().is_some_and(|modifiers| {
                    !modifiers.is_empty()
                        && modifiers.iter().all(temporary_static_modifier_supported)
                }),
        ),
        _ => None,
    }
}

impl GameEngine {
    /// Executes the created-rule effects; `false` leaves the effect to the
    /// other domains.
    pub(super) fn execute_created_rule_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("installCreatedTrigger") => {
                // A chosen characteristic is materialized before this
                // instruction runs; one whose choice has not been made yet
                // has no value for the created rule to keep.
                if super::created_trigger_matchers::created_event_reads_resolution_decision(
                    &effect["event"],
                ) {
                    return Err(EngineError::new(
                        "a created trigger's event reads a choice this resolution has not made",
                    ));
                }
                self.install_created_trigger(effect, stack_object, bindings);
                Ok(true)
            }
            Some("installTemporaryStaticModifiers") => {
                self.install_temporary_static_modifiers(effect, stack_object, bindings);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// The lifetime fields of a created rule. `None` when the player whose
    /// next turn ends it no longer takes turns: the rule then lasts until
    /// the end of the game, like any effect waiting for that turn.
    pub(super) fn created_rule_lifetime(
        &self,
        duration: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Value {
        match value_kind(duration) {
            Some("untilEndOfCurrentTurn") => {
                json!({ "expiresAfterTurn": self.state.turn_number })
            }
            Some("untilNextTurn") => {
                let ends_before_turn = self
                    .resolve_player(&duration["player"], stack_object, bindings)
                    .and_then(|player_id| self.next_turn_number_for_player(&player_id));
                json!({ "endsBeforeTurn": ends_before_turn })
            }
            // The effect lasts through that player's next turn; a player
            // who takes no more turns leaves it until the end of the game.
            Some("untilEndOfNextTurn") => self
                .resolve_player(&duration["player"], stack_object, bindings)
                .and_then(|player_id| self.next_turn_number_for_player(&player_id))
                .map_or_else(|| json!({}), |last| json!({ "expiresAfterTurn": last })),
            // It ends as that player's next upkeep begins (CR 503.1), after
            // the untap step of that turn.
            Some("untilNextUpkeep") => self
                .resolve_player(&duration["player"], stack_object, bindings)
                .and_then(|player_id| self.next_turn_number_for_player(&player_id))
                .map_or_else(|| json!({}), |turn| json!({ "endsAtUpkeepOfTurn": turn })),
            // Only during the created turn; a turn the program did not
            // create leaves a rule that never applies.
            Some("duringCreatedTurn") => json!({
                "duringCreatedTurnId": self.resolve_created_turn(&duration["turn"], bindings),
            }),
            _ => json!({}),
        }
    }

    /// Whether a created rule still applies this turn.
    pub(super) fn created_rule_active(&self, modifier: &Value) -> bool {
        let turn = u64::from(self.state.turn_number);
        modifier
            .get("duringCreatedTurnId")
            .is_none_or(|turn_id| self.created_turn_is_current(turn_id))
            && modifier["expiresAfterTurn"]
                .as_u64()
                .is_none_or(|last| turn <= last)
            && modifier["endsBeforeTurn"]
                .as_u64()
                .is_none_or(|end| turn < end)
            && modifier["endsAtUpkeepOfTurn"]
                .as_u64()
                .is_none_or(|end| turn < end || (turn == end && self.state.step == GameStep::Untap))
    }

    /// Removes created rules whose lifetime ended.
    fn prune_created_rules(&mut self) {
        let expired = self
            .state
            .rule_modifiers
            .iter()
            .map(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some(CREATED_TRIGGER | CREATED_STATIC_MODIFIERS)
                ) && match modifier.get("duringCreatedTurnId") {
                    // A rule waiting for its created turn is not over yet.
                    Some(turn_id) => !self.created_turn_remains(turn_id),
                    None => !self.created_rule_active(modifier),
                }
            })
            .collect::<Vec<_>>();
        let mut index = 0;
        self.state.rule_modifiers.retain(|_| {
            let keep = !expired[index];
            index += 1;
            keep
        });
    }

    /// The source of a created rule: the creating ability's source, with
    /// that ability's controller (CR 603.7d-e, 611.2).
    fn created_rule_source(stack_object: &StackObject, controller_id: &str) -> CardInstance {
        let mut source = stack_object.card.clone();
        source.controller = controller_id.to_string();
        source
    }

    fn next_created_rule_id(&self) -> u64 {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some(CREATED_TRIGGER | CREATED_STATIC_MODIFIERS)
                )
            })
            .filter_map(|modifier| modifier["createdRuleId"].as_u64())
            .max()
            .map_or(1, |id| id + 1)
    }

    fn install_created_trigger(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) {
        let Some(controller_id) =
            self.resolve_player(&effect["controller"], stack_object, bindings)
        else {
            return;
        };
        self.prune_created_rules();
        // What the trigger's actions read from the creating ability: the
        // declared targets and event objects it captured with their
        // incarnation (CR 603.7c, 400.7).
        let mut captured = serde_json::Map::new();
        if let Some(captures) = effect.get("captureReferences") {
            captured.insert(
                super::captured_binding::CAPTURED_REFERENCES_KEY.to_string(),
                self.capture_delayed_references(captures, stack_object, bindings),
            );
        }
        let mut rule = created_rule(
            effect,
            super::captured_binding::captured_program(effect).into_owned(),
        );
        rule[CREATED_DECISIONS] = Value::Object(captured);
        if effect.get(EVENT_OBJECTS).is_some() {
            let objects = self
                .permanents_damaged_by_resolving_object(stack_object)
                .into_iter()
                .filter_map(|instance_id| {
                    let (player_index, card_index) = self.permanent_position(&instance_id)?;
                    let live = &self.state.players[player_index].battlefield[card_index];
                    let identity = Self::tracked_zone_identity(live)?.to_string();
                    Some((instance_id, Value::String(identity)))
                })
                .collect::<serde_json::Map<_, _>>();
            rule[EVENT_OBJECTS] = Value::Object(objects);
        }
        let mut modifier = json!({
            "kind": CREATED_TRIGGER,
            "createdRuleId": self.next_created_rule_id(),
            "controllerId": controller_id,
            "sourceCard": Self::created_rule_source(stack_object, &controller_id),
            "rule": rule,
            "oneShot": effect["oneShot"].as_bool().unwrap_or(true),
        });
        if let Value::Object(lifetime) =
            self.created_rule_lifetime(&effect["duration"], stack_object, bindings)
        {
            for (key, value) in lifetime {
                modifier[key] = value;
            }
        }
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "createdTriggerInstalled",
            Some(controller_id),
            Some(stack_object.card.instance_id.clone()),
            modifier,
        );
    }

    fn install_temporary_static_modifiers(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) {
        self.prune_created_rules();
        let controller_id = stack_object.controller.clone();
        let mut modifier = json!({
            "kind": CREATED_STATIC_MODIFIERS,
            "createdRuleId": self.next_created_rule_id(),
            "controllerId": controller_id,
            "sourceCard": Self::created_rule_source(stack_object, &controller_id),
            "modifiers": self.locked_temporary_static_modifiers(&effect["modifiers"], stack_object, bindings),
        });
        if let Value::Object(lifetime) =
            self.created_rule_lifetime(&effect["duration"], stack_object, bindings)
        {
            for (key, value) in lifetime {
                modifier[key] = value;
            }
        }
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "temporaryStaticModifiersInstalled",
            Some(controller_id),
            Some(stack_object.card.instance_id.clone()),
            modifier,
        );
    }

    /// The static modifier sites of the created continuous effects still
    /// in force, read with the battlefield sites (CR 611.2a).
    pub(super) fn effect_created_static_modifier_sites(
        &self,
    ) -> Vec<BattlefieldStaticModifierSite> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some(CREATED_STATIC_MODIFIERS)
                    && self.created_rule_active(modifier)
            })
            .filter_map(|modifier| {
                let source =
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone()).ok()?;
                Some(
                    modifier["modifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .map(
                            |(modifier_index, static_modifier)| BattlefieldStaticModifierSite {
                                source: source.clone(),
                                rule_index: usize::MAX,
                                modifier_index,
                                modifier: static_modifier.clone(),
                                outer_rule_supported: true,
                                outer_condition: None,
                            },
                        )
                        .collect::<Vec<_>>(),
                )
            })
            .flatten()
            // The static rules of emblems function from the command zone
            // for the rest of the game (CR 114.4).
            .chain(self.emblem_static_modifier_sites())
            .collect()
    }

    /// The created triggers in force, with their source and rule, then the
    /// triggered rules of emblems that these sites publish (CR 114.4).
    fn active_created_triggers(&self) -> Vec<(CreatedTriggerKey, CardInstance, Value, bool)> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some(CREATED_TRIGGER) && self.created_rule_active(modifier)
            })
            .filter_map(|modifier| {
                let source =
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone()).ok()?;
                Some((
                    CreatedTriggerKey::Created(modifier["createdRuleId"].as_u64()?),
                    source,
                    modifier["rule"].clone(),
                    modifier["oneShot"].as_bool().unwrap_or(true),
                ))
            })
            .chain(
                self.emblem_created_triggers()
                    .into_iter()
                    .map(|(id, emblem, rule)| (CreatedTriggerKey::Emblem(id), emblem, rule, false)),
            )
            .collect()
    }

    /// The created triggers in force that stay once they trigger, each with
    /// the object that observes for it.
    pub(super) fn lasting_created_triggers(&self) -> Vec<(CardInstance, Value)> {
        self.active_created_triggers()
            .into_iter()
            .filter(|(_, _, _, one_shot)| !one_shot)
            .filter_map(|(_, source, rule, _)| {
                self.created_trigger_observer(&source, &rule)
                    .map(|observer| (observer, rule))
            })
            .collect()
    }

    /// A one-shot created trigger leaves once it triggered (CR 603.7c).
    fn consume_created_triggers(&mut self, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some(CREATED_TRIGGER)
                || modifier["createdRuleId"]
                    .as_u64()
                    .is_none_or(|id| !ids.contains(&id))
        });
    }

    /// The object whose events a created trigger observes in the subject
    /// role: its followed object while that object is the same permanent
    /// (CR 400.7), seen with the trigger's controller so that relative
    /// players read from the trigger (CR 603.7d-e); otherwise its source.
    /// `None` once the followed object is gone: the trigger can no longer
    /// trigger (CR 603.7c).
    fn created_trigger_observer(
        &self,
        source: &CardInstance,
        rule: &Value,
    ) -> Option<CardInstance> {
        let Some(binding) = rule[FOLLOWED_OBJECT].as_str() else {
            return Some(source.clone());
        };
        let record =
            &rule[CREATED_DECISIONS][super::captured_binding::CAPTURED_REFERENCES_KEY][binding];
        let identity = record["identity"].as_str()?;
        let (player_index, card_index) = self.permanent_position(record["object"].as_str()?)?;
        let live = &self.state.players[player_index].battlefield[card_index];
        (Self::tracked_zone_identity(live) == Some(identity)).then(|| {
            let mut observer = live.clone();
            observer.controller = source.controller.clone();
            observer
        })
    }

    /// The created triggers matching one occurrence, consuming the one-shot
    /// ones among them. A trigger over a followed object is matched with
    /// that object as its observer and ends once the object is gone.
    pub(super) fn take_created_triggers(
        &mut self,
        matches: impl Fn(&Self, &CardInstance, &Value) -> bool,
    ) -> Vec<(CardInstance, Value)> {
        let engine: &Self = self;
        let mut lapsed = Vec::new();
        let matched = engine
            .active_created_triggers()
            .into_iter()
            .filter(
                |(key, source, rule, _)| match engine.created_trigger_observer(source, rule) {
                    Some(observer) => matches(engine, &observer, rule),
                    None => {
                        if let CreatedTriggerKey::Created(id) = key {
                            lapsed.push(*id);
                        }
                        false
                    }
                },
            )
            .collect::<Vec<_>>();
        let consumed = matched
            .iter()
            .filter(|(_, _, _, one_shot)| *one_shot)
            .filter_map(|(key, ..)| match key {
                CreatedTriggerKey::Created(id) => Some(*id),
                CreatedTriggerKey::Emblem(_) => None,
            })
            .chain(lapsed)
            .collect::<Vec<_>>();
        self.consume_created_triggers(&consumed);
        // Each trigger of an emblem counts one use of a counted boon.
        let emblem_triggers = matched
            .iter()
            .filter_map(|(key, ..)| match key {
                CreatedTriggerKey::Emblem(id) => Some(*id),
                CreatedTriggerKey::Created(_) => None,
            })
            .collect::<Vec<_>>();
        self.record_emblem_triggers(&emblem_triggers);
        matched
            .into_iter()
            .map(|(_, source, rule, _)| (source, rule))
            .collect()
    }

    /// The decisions a created trigger captured when it was created, added
    /// to the decisions of its occurrence (`publish_triggered_ability`).
    pub(super) fn merge_created_trigger_decisions(
        rule: &Value,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        if let Some(captured) = rule[CREATED_DECISIONS].as_object() {
            for (key, value) in captured {
                decisions.insert(key.clone(), value.clone());
            }
        }
    }

    /// Publishes the created triggers of one zone change (CR 603.6, 603.10a)
    /// with the occurrence's decisions.
    pub(super) fn publish_created_zone_change_triggers(
        &mut self,
        group: ZoneChangeGroup,
        record: &ZoneChangeRecord<'_>,
        decisions: &BTreeMap<String, Value>,
    ) {
        let triggers = self.take_created_triggers(|engine, source, rule| {
            event_object_admitted(rule, record.object)
                && engine.rule_matches_zone_change(rule, group, record, source)
        });
        for (source, rule) in triggers {
            self.publish_triggered_ability(
                &source,
                rule,
                decisions.clone(),
                None,
                CapturedOccurrence::Live,
                TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// Publishes the created triggers of one damage record (CR 120.3) with
    /// the occurrence's decisions; aggregated patterns never reach here.
    pub(super) fn publish_created_damage_triggers(
        &mut self,
        group: DamageGroup,
        record: &DamageEventRecord,
        decisions: &BTreeMap<String, Value>,
    ) {
        let triggers = self.take_created_triggers(|engine, source, rule| {
            engine.rule_matches_damage_record(rule, group, record, source) == Some(false)
        });
        for (source, rule) in triggers {
            self.publish_triggered_ability(
                &source,
                rule,
                decisions.clone(),
                None,
                CapturedOccurrence::Live,
                TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// Publishes the created triggers of declared attackers: one occurrence
    /// per matching attack record, naming the attacker and the player it
    /// attacks (CR 508.1, 506.2).
    pub(super) fn publish_created_attack_triggers(&mut self, records: &[CombatEventRecord]) {
        let groups = [
            PublicationGroup::AttackControlled,
            PublicationGroup::AttackSource,
        ];
        let mut occurrences = Vec::new();
        for record in records {
            let triggers = self.take_created_triggers(|engine, source, rule| {
                groups
                    .iter()
                    .any(|group| engine.rule_matches_combat_record(rule, *group, record, source))
            });
            for (source, rule) in triggers {
                occurrences.push((
                    source,
                    rule,
                    BTreeMap::from([
                        (
                            "triggeringPermanentId".to_string(),
                            Value::String(record.attacker.clone()),
                        ),
                        (
                            "triggeringPlayerId".to_string(),
                            Value::String(record.defending_player.clone()),
                        ),
                    ]),
                ));
            }
        }
        for (source, rule, decisions) in occurrences {
            self.publish_triggered_ability(
                &source,
                rule,
                decisions,
                None,
                CapturedOccurrence::Live,
                TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// The created triggers of one spell cast, for the cast publication's
    /// shared decisions (CR 601.2i).
    pub(super) fn take_created_spell_cast_triggers(
        &mut self,
        record: &CastEventRecord<'_>,
    ) -> Vec<(CardInstance, Value, TriggerOrigin)> {
        self.take_created_triggers(|engine, source, rule| {
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| {
                    engine.spell_cast_matches(event, record, source, CastSubject::AnySpell)
                })
        })
        .into_iter()
        .map(|(source, rule)| (source, rule, TriggerOrigin::Delayed))
        .collect()
    }

    /// A `nextUntapStep` window may name the one player whose untap step it
    /// is (CR 502.3); no other window carries a player.
    pub(super) fn untap_window_player_supported(duration: &Value) -> bool {
        duration.get("player").is_none_or(|player| {
            value_kind(duration) == Some("nextUntapStep") && player_reference_supported(player)
        })
    }

    /// Installs one permanent's untap restriction for its window (CR 502.3,
    /// 611.2b). A `for as long as` window never starts unless the watched
    /// state of the same source object holds now.
    pub(super) fn install_untap_restriction(
        &mut self,
        instance_id: &str,
        duration: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) {
        let source_id = stack_object.card.instance_id.clone();
        let modifier = match value_kind(duration) {
            Some("nextUntapStep") => {
                let mut modifier = json!({
                    "kind": "skipNextUntap",
                    "sourceCardInstanceId": source_id,
                    "cardInstanceId": instance_id,
                });
                if duration.get("player").is_some() {
                    let Some(player_id) =
                        self.resolve_player(&duration["player"], stack_object, bindings)
                    else {
                        return;
                    };
                    modifier[UNTAP_STEP_PLAYER] = Value::String(player_id);
                }
                modifier
            }
            Some("whileSourceControlled") => json!({
                "kind": "doesNotUntapWhileSourceControlled",
                "sourceCardInstanceId": source_id,
                "cardInstanceId": instance_id,
            }),
            Some(window @ ("whileSourceTapped" | "whileSourceOnBattlefield")) => {
                if !self.source_state_window_holds(stack_object, window) {
                    return;
                }
                json!({
                    "kind": SOURCE_STATE_UNTAP_RESTRICTION,
                    "sourceState": source_state_name(window),
                    "sourceCardInstanceId": source_id,
                    "sourceIdentity": Self::tracked_zone_identity(&stack_object.card),
                    "cardInstanceId": instance_id,
                })
            }
            _ => return,
        };
        self.state.rule_modifiers.push(modifier);
    }

    /// CR 611.2b: whether a `for as long as SOURCE remains ...` window may
    /// start: the same source object (CR 400.7) is on the battlefield and,
    /// for `remains tapped`, tapped.
    pub(super) fn source_state_window_holds(
        &self,
        stack_object: &StackObject,
        window: &str,
    ) -> bool {
        self.permanent_position(&stack_object.card.instance_id)
            .is_some_and(|(player, index)| {
                let source = &self.state.players[player].battlefield[index];
                Self::tracked_zone_identity(source)
                    == Self::tracked_zone_identity(&stack_object.card)
                    && (window != "whileSourceTapped" || source.tapped)
            })
    }

    /// Records a control change that lasts while its source holds a state
    /// (CR 611.2b, 613.1b); `refresh_control_effects` restores the original
    /// controller once it lapses. `while_controlled` conjoins the window
    /// with `you control SOURCE` (`whileAll`): the change also lapses the
    /// first time the source's controller is no longer `controller_id`.
    pub(super) fn record_source_state_control(
        &mut self,
        stack_object: &StackObject,
        window: &str,
        while_controlled: bool,
        target_id: &str,
        original_controller: &str,
        controller_id: &str,
    ) {
        let mut modifier = json!({
            "kind": SOURCE_STATE_CONTROL,
            "sourceState": source_state_name(window),
            "sourceCardInstanceId": stack_object.card.instance_id,
            "sourceIdentity": Self::tracked_zone_identity(&stack_object.card),
            "sourceController": controller_id,
            "targetCardInstanceId": target_id,
            "originalController": original_controller,
        });
        if while_controlled {
            modifier[SOURCE_CONTROLLED_FIELD] = Value::Bool(true);
        }
        self.state.rule_modifiers.push(modifier);
    }

    /// For a source-state control change, whether it lapsed; `None` for any
    /// other control modifier.
    pub(super) fn source_state_control_lapsed(&self, modifier: &Value) -> Option<bool> {
        (value_kind(modifier) == Some(SOURCE_STATE_CONTROL))
            .then(|| !self.untap_restriction_source_state_holds(modifier))
    }

    /// Whether the watched state of a lasting source-state effect still
    /// holds: the same source object (CR 400.7) on the battlefield and, for
    /// `remains tapped`, tapped; for a window conjoined with `you control
    /// SOURCE`, still controlled by the recorded controller.
    fn untap_restriction_source_state_holds(&self, modifier: &Value) -> bool {
        let Some((player, index)) = modifier["sourceCardInstanceId"]
            .as_str()
            .and_then(|source_id| self.permanent_position(source_id))
        else {
            return false;
        };
        let source = &self.state.players[player].battlefield[index];
        modifier["sourceIdentity"].as_str() == Self::tracked_zone_identity(source)
            && (modifier["sourceState"].as_str() != Some("tapped") || source.tapped)
            && (modifier[SOURCE_CONTROLLED_FIELD].as_bool() != Some(true)
                || modifier["sourceController"].as_str() == Some(source.controller.as_str()))
    }

    /// Whether a lasting `for as long as SOURCE remains ...` restriction keeps
    /// `permanent` tapped during its controller's untap step.
    pub(super) fn source_state_untap_restriction_holds(&self, permanent: &CardInstance) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(SOURCE_STATE_UNTAP_RESTRICTION)
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && self.untap_restriction_source_state_holds(modifier)
        })
    }

    /// CR 611.2b: a `for as long as` effect ends the first time its state
    /// stops holding and does not resume if the state holds again later.
    pub(super) fn end_lapsed_source_state_untap_restrictions(&mut self) {
        let lapsed = self
            .state
            .rule_modifiers
            .iter()
            .map(|modifier| {
                value_kind(modifier) == Some(SOURCE_STATE_UNTAP_RESTRICTION)
                    && !self.untap_restriction_source_state_holds(modifier)
            })
            .collect::<Vec<_>>();
        let mut index = 0;
        self.state.rule_modifiers.retain(|_| {
            let keep = !lapsed[index];
            index += 1;
            keep
        });
    }

    /// The active player's permanents a next-untap-step restriction keeps
    /// tapped in this untap step (CR 502.3). A restriction naming a player
    /// applies only during that player's untap step.
    pub(super) fn next_untap_step_restricted(&self, active_player_id: &str) -> BTreeSet<String> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("skipNextUntap"))
            .filter(|modifier| {
                modifier[UNTAP_STEP_PLAYER]
                    .as_str()
                    .is_none_or(|player| player == active_player_id)
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str())
            .filter(|instance_id| {
                self.permanent_position(instance_id)
                    .is_some_and(|(player_index, _)| {
                        self.state.players[player_index].id == active_player_id
                    })
            })
            .map(ToOwned::to_owned)
            .collect()
    }

    /// The next-untap-step restrictions this untap step consumed: those of
    /// the permanents it kept tapped, and every restriction naming the
    /// active player's untap step (that step has now happened).
    pub(super) fn expire_next_untap_restrictions(
        &mut self,
        active_player_id: &str,
        kept_tapped: &BTreeSet<String>,
    ) {
        self.state.rule_modifiers.retain(|modifier| {
            if value_kind(modifier) != Some("skipNextUntap") {
                return true;
            }
            match modifier[UNTAP_STEP_PLAYER].as_str() {
                Some(player) => player != active_player_id,
                None => !modifier["cardInstanceId"]
                    .as_str()
                    .is_some_and(|instance_id| kept_tapped.contains(instance_id)),
            }
        });
    }
}
