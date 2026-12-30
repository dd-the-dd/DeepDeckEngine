//! Generic event model, damage family (docs/oracle-event-model.md).
//!
//! Each damage a source deals to one recipient is one typed record: source,
//! the source's last-known controller, recipient (player or permanent),
//! amount, combat flag and the simultaneous event it belongs to (CR 120.1,
//! 120.2, 603.2c). A trigger's damage event is a pattern of the same shape;
//! one matcher evaluates every pattern. The historical damage kinds are read
//! as patterns with their established publication point and bindings.
use super::*;

/// Binding of the simultaneous damage event an aggregated trigger observes.
const DAMAGE_EVENT_BATCH: &str = "damageEventBatch";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DamageRecipientRecord {
    Player(String),
    Permanent(String),
}

/// One damage dealt by one source to one recipient.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DamageEventRecord {
    pub source: String,
    /// The source's controller when it dealt the damage (its last-known
    /// information if it is no longer on the battlefield or the stack).
    pub source_controller: Option<String>,
    pub recipient: DamageRecipientRecord,
    pub amount: i32,
    pub combat: bool,
    /// The simultaneous event (one instruction, one combat damage step);
    /// `None` when the damage is its own event.
    pub batch: Option<u64>,
}

impl DamageRecipientRecord {
    /// The recipient's identity in an event's per-recipient damage totals.
    fn total_key(&self) -> String {
        match self {
            Self::Player(id) => format!("player:{id}"),
            Self::Permanent(id) => format!("permanent:{id}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DamageSourcePattern<'a> {
    /// The trigger source itself.
    Source,
    /// The permanent the trigger source is attached to.
    AttachedTo,
    /// A battlefield permanent matching the shared damage query
    /// (`controller` relation, `where`, `excludeSource`).
    Permanents(&'a Value),
    /// Any object dealing the damage (CR 120.1: a permanent, a spell or a
    /// card), related to the observer by the controller the record keeps
    /// (its last known information) and an optional `excludeSource`.
    Objects(&'a Value),
    /// A spell on the stack dealing the damage as it resolves (CR 120.1,
    /// 608.2), related to the observer by the controller the record keeps
    /// and filtered on the spell card's characteristics
    /// (`{kind: spells, controller?, where?}`).
    Spells(&'a Value),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DamageRecipientPattern<'a> {
    /// Any recipient: the pattern observes the source's whole damage event.
    Any,
    /// A player in the given relation to the trigger source.
    Player(&'a Value),
    /// A permanent matching the shared damage query.
    Permanents(&'a Value),
    /// Any player (the historical combat-damage-to-player kinds).
    AnyPlayer,
    /// The trigger source itself.
    Source,
    /// A permanent its controller controls, with the effective filter.
    ControlledBySourceController(&'a Value),
    /// The permanent the trigger source is attached to (`enchanted creature
    /// is dealt damage`).
    AttachedTo,
}

/// The established publication point of a damage pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DamageGroup {
    /// Every battlefield observer of a dealt-damage record.
    SourceObservers,
    /// Observers of a permanent their controller controls being dealt damage.
    ControlledRecipient,
    /// The damaged permanent's own abilities.
    RecipientSelf,
    /// Observers of combat damage dealt to a player.
    CombatToPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DamageEventPattern<'a> {
    source: Option<DamageSourcePattern<'a>>,
    recipient: DamageRecipientPattern<'a>,
    /// `Some(true)` combat damage only, `Some(false)` noncombat only.
    combat: Option<bool>,
    /// One trigger per source and simultaneous event, with the total amount
    /// (`whenever SOURCE deals damage`).
    aggregated: bool,
    /// The dealt amount's bound (`exactly N`, `N or more`).
    amount: Option<DamageAmountBound>,
    /// `one or more SOURCES deal damage [to RECIPIENT]` (CR 603.2c): one
    /// trigger per simultaneous event (and per recipient when one is
    /// written) for every matching source together, with their total.
    source_batch: bool,
    /// `... to one or more players` after a source batch (`recipientBatch`):
    /// one trigger per simultaneous event for every matching recipient
    /// together, never one per damaged recipient (CR 603.2c).
    recipient_batch: bool,
    pub group: DamageGroup,
}

/// A bound on a dealt amount. With `recipient_total`, the bound reads the
/// damage the recipient was dealt in the whole simultaneous event, from every
/// source (`is dealt 3 or more damage`, CR 120.3, 603.2c); otherwise the one
/// record's amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DamageAmountBound {
    minimum: i64,
    maximum: Option<i64>,
    recipient_total: bool,
}

impl DamageAmountBound {
    fn admits(self, amount: i64) -> bool {
        amount >= self.minimum && self.maximum.is_none_or(|maximum| amount <= maximum)
    }
}

/// How a matching damage pattern publishes its trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DamageTriggerMode {
    /// One trigger per record.
    PerRecord,
    /// One trigger per source and simultaneous event.
    PerSourceEvent,
    /// One trigger per recipient and simultaneous event, once its total
    /// reaches the minimum.
    PerRecipientEvent { minimum: i64 },
    /// One trigger per simultaneous event for a batch of sources, and per
    /// recipient of that event when the pattern writes one (CR 603.2c).
    PerSourceBatch { per_recipient: bool },
}

impl DamageEventPattern<'_> {
    /// Whether an observer outside the battlefield (a card in a graveyard,
    /// a face-up command-zone card, CR 113.6) can read this pattern: a
    /// dealt-damage record of the source observers whose source and
    /// recipient are not related to the observer's own permanent identity
    /// (itself, the permanent it is attached to, the permanents its
    /// controller controls as recipients of the controlled-recipient group).
    pub(super) fn observable_off_battlefield(&self) -> bool {
        self.group == DamageGroup::SourceObservers
            && !matches!(
                self.source,
                Some(DamageSourcePattern::Source | DamageSourcePattern::AttachedTo)
            )
            && !matches!(
                self.recipient,
                DamageRecipientPattern::Source | DamageRecipientPattern::AttachedTo
            )
    }

    /// One trigger per source and simultaneous event (`one or more`), or
    /// per recipient and event for a recipient total: never one per record.
    pub(super) fn aggregated(&self) -> bool {
        self.mode() != DamageTriggerMode::PerRecord
    }

    /// Whether the pattern publishes one trigger per simultaneous event for
    /// a batch of sources (`one or more creatures you control deal ...`,
    /// CR 603.2c).
    pub(super) fn source_batched(&self) -> bool {
        matches!(self.mode(), DamageTriggerMode::PerSourceBatch { .. })
    }

    fn mode(&self) -> DamageTriggerMode {
        match self.amount {
            Some(bound) if bound.recipient_total => DamageTriggerMode::PerRecipientEvent {
                minimum: bound.minimum,
            },
            _ if self.source_batch => DamageTriggerMode::PerSourceBatch {
                per_recipient: self.recipient != DamageRecipientPattern::Any
                    && !self.recipient_batch,
            },
            _ if self.aggregated => DamageTriggerMode::PerSourceEvent,
            _ => DamageTriggerMode::PerRecord,
        }
    }
}

/// `amount: {minimum, maximum?}` with an optional `amountScope`
/// (`record` by default, `recipientEvent`). A recipient total has no maximum:
/// the total only grows during the event.
fn damage_amount_bound(event: &Value) -> Option<Option<DamageAmountBound>> {
    let Some(amount) = event.get("amount") else {
        return event.get("amountScope").is_none().then_some(None);
    };
    let fields = amount.as_object()?;
    if !fields
        .keys()
        .all(|key| matches!(key.as_str(), "minimum" | "maximum"))
    {
        return None;
    }
    let minimum = amount["minimum"].as_i64().filter(|minimum| *minimum >= 1)?;
    let maximum = match amount.get("maximum") {
        None => None,
        Some(maximum) => Some(maximum.as_i64().filter(|maximum| *maximum >= minimum)?),
    };
    let recipient_total = match event.get("amountScope").map(Value::as_str) {
        None | Some(Some("record")) => false,
        Some(Some("recipientEvent")) => true,
        Some(_) => return None,
    };
    if recipient_total && maximum.is_some() {
        return None;
    }
    Some(Some(DamageAmountBound {
        minimum,
        maximum,
        recipient_total,
    }))
}

fn damage_kind_flags(event: &Value) -> Option<Option<bool>> {
    let combat_only = match event.get("combatOnly") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let noncombat_only = match event.get("noncombatOnly") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    match (combat_only, noncombat_only) {
        (true, true) => None,
        (true, false) => Some(Some(true)),
        (false, true) => Some(Some(false)),
        (false, false) => Some(None),
    }
}

fn damage_source_pattern(source: &Value) -> Option<DamageSourcePattern<'_>> {
    match value_kind(source) {
        Some("self") => Some(DamageSourcePattern::Source),
        Some("attachedPermanent") if value_kind(&source["attachment"]) == Some("self") => {
            Some(DamageSourcePattern::AttachedTo)
        }
        Some("permanents")
            if damage_permanent_query_supported(source)
                && source.get("excludeSource").is_none_or(Value::is_boolean) =>
        {
            Some(DamageSourcePattern::Permanents(source))
        }
        Some("objects") if damage_objects_source_supported(source) => {
            Some(DamageSourcePattern::Objects(source))
        }
        Some("spells") if damage_spells_source_supported(source) => {
            Some(DamageSourcePattern::Spells(source))
        }
        _ => None,
    }
}

/// `{kind: spells, controller?, where?}`: a spell source with an optional
/// controller relation and a filter on its card's characteristics.
fn damage_spells_source_supported(source: &Value) -> bool {
    source.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| matches!(key.as_str(), "kind" | "controller" | "where"))
    }) && source
        .get("controller")
        .is_none_or(player_action_events::event_player_reference_supported)
        && source.get("where").is_none_or(card_filter_supported)
}

/// `{kind: objects, controller?, excludeSource?}`: no characteristic filter,
/// since a source off the battlefield has no effective characteristics here.
fn damage_objects_source_supported(source: &Value) -> bool {
    source.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| matches!(key.as_str(), "kind" | "controller" | "excludeSource"))
    }) && source
        .get("controller")
        .is_none_or(player_action_events::event_player_reference_supported)
        && source.get("excludeSource").is_none_or(Value::is_boolean)
}

fn damage_permanent_query_supported(query: &Value) -> bool {
    query
        .get("where")
        .is_none_or(event_model::event_subject_filter_supported)
        && query
            .get("controller")
            .is_none_or(player_action_events::event_player_reference_supported)
}

fn damage_recipient_pattern(recipient: &Value) -> Option<DamageRecipientPattern<'_>> {
    match value_kind(recipient) {
        Some("player")
            if player_action_events::event_player_reference_supported(&recipient["player"]) =>
        {
            Some(DamageRecipientPattern::Player(&recipient["player"]))
        }
        Some("permanent") if damage_permanent_query_supported(recipient) => {
            Some(DamageRecipientPattern::Permanents(recipient))
        }
        Some("attachedPermanent") if value_kind(&recipient["attachment"]) == Some("self") => {
            Some(DamageRecipientPattern::AttachedTo)
        }
        Some("self")
            if recipient
                .as_object()
                .is_some_and(|fields| fields.len() == 1) =>
        {
            Some(DamageRecipientPattern::Source)
        }
        _ => None,
    }
}

fn is_source_controller(player: &Value) -> bool {
    value_kind(player) == Some("controllerOf")
        && matches!(
            value_kind(&player["object"]),
            Some("self" | "abilitySource")
        )
}

/// Reads a historical damage kind or a generic `dealDamage` pattern.
/// `None` for another family; `Some(Err(()))` when an attribute cannot be
/// evaluated by the matcher (the rule is unsupported, never widened).
pub(super) fn damage_event_pattern(event: &Value) -> Option<Result<DamageEventPattern<'_>, ()>> {
    let pattern = match value_kind(event)? {
        "damageDealtBySource" => (|| {
            Some(DamageEventPattern {
                source: Some(damage_source_pattern(&event["source"])?),
                recipient: damage_recipient_pattern(&event["recipient"])?,
                combat: damage_kind_flags(event)?,
                aggregated: false,
                amount: None,
                source_batch: false,
                recipient_batch: false,
                group: DamageGroup::SourceObservers,
            })
        })(),
        "eventPattern" if event["lemma"].as_str() == Some("dealDamage") => (|| {
            let known = event.as_object()?.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "kind"
                        | "lemma"
                        | "source"
                        | "recipient"
                        | "combatOnly"
                        | "noncombatOnly"
                        | "aggregation"
                        | "amount"
                        | "amountScope"
                        | "recipientBatch"
                )
            });
            if !known {
                return None;
            }
            // `deals damage to one or more PERMANENTS`: one trigger per
            // source and simultaneous event for a written recipient too.
            // `one or more SOURCES deal damage`: every matching source of
            // one simultaneous event together (`sourceBatch`).
            let (batch, source_batch) = match event.get("aggregation").map(Value::as_str) {
                None => (false, false),
                Some(Some("oneOrMore")) => (true, false),
                Some(Some("sourceBatch")) => (false, true),
                Some(_) => return None,
            };
            let recipient = match event.get("recipient") {
                None => DamageRecipientPattern::Any,
                Some(recipient) => damage_recipient_pattern(recipient)?,
            };
            // A received-damage pattern may omit the source: damage from
            // any source to the recipient (CR 120.3). A whole-event pattern
            // always names its source.
            let source = match event.get("source") {
                None if recipient != DamageRecipientPattern::Any => None,
                None => return None,
                Some(source) => Some(damage_source_pattern(source)?),
            };
            // A batch names its source: one event of one source.
            if batch && source.is_none() {
                return None;
            }
            // A source batch names a source population and bounds no amount
            // (the batch total is the bound's own concern).
            if source_batch
                && (event.get("amount").is_some()
                    || !matches!(
                        source,
                        Some(DamageSourcePattern::Permanents(_) | DamageSourcePattern::Objects(_))
                    ))
            {
                return None;
            }
            // A recipient batch joins a source batch of player recipients
            // (`one or more creatures deal combat damage to one or more
            // players`); it is never a field of another aggregation.
            let recipient_batch = match event.get("recipientBatch") {
                None => false,
                Some(Value::Bool(true))
                    if source_batch && matches!(recipient, DamageRecipientPattern::Player(_)) =>
                {
                    true
                }
                Some(_) => return None,
            };
            // A recipient total needs one written recipient and no source
            // batch: it counts every source's damage to that recipient.
            let amount = damage_amount_bound(event)?;
            if amount.is_some_and(|bound| bound.recipient_total)
                && (batch || recipient == DamageRecipientPattern::Any)
            {
                return None;
            }
            Some(DamageEventPattern {
                source,
                aggregated: !source_batch && (batch || recipient == DamageRecipientPattern::Any),
                recipient,
                combat: damage_kind_flags(event)?,
                amount,
                source_batch,
                recipient_batch,
                group: DamageGroup::SourceObservers,
            })
        })(),
        "controlledPermanentDealtDamage" => (|| {
            (is_source_controller(&event["player"]) && card_filter_supported(&event["where"]))
                .then_some(())?;
            Some(DamageEventPattern {
                source: None,
                recipient: DamageRecipientPattern::ControlledBySourceController(&event["where"]),
                combat: damage_kind_flags(event)?,
                aggregated: false,
                amount: None,
                source_batch: false,
                recipient_batch: false,
                group: DamageGroup::ControlledRecipient,
            })
        })(),
        "permanentDealtDamage" => (|| {
            (value_kind(&event["object"]) == Some("self")).then_some(())?;
            Some(DamageEventPattern {
                source: None,
                recipient: DamageRecipientPattern::Source,
                combat: damage_kind_flags(event)?,
                aggregated: false,
                amount: None,
                source_batch: false,
                recipient_batch: false,
                group: DamageGroup::RecipientSelf,
            })
        })(),
        "combatDamageToPlayer" | "attachedPermanentCombatDamageToPlayer" => (|| {
            let source = if value_kind(event) == Some("combatDamageToPlayer") {
                matches!(value_kind(&event["source"]), Some("self" | "abilitySource"))
                    .then_some(DamageSourcePattern::Source)?
            } else {
                DamageSourcePattern::AttachedTo
            };
            Some(DamageEventPattern {
                source: Some(source),
                recipient: DamageRecipientPattern::AnyPlayer,
                combat: Some(true),
                aggregated: false,
                amount: None,
                source_batch: false,
                recipient_batch: false,
                group: DamageGroup::CombatToPlayer,
            })
        })(),
        _ => return None,
    };
    Some(pattern.ok_or(()))
}

pub(super) fn damage_event_supported(event: &Value) -> Option<bool> {
    damage_event_pattern(event).map(|pattern| pattern.is_ok())
}

pub(super) fn rule_damage_patterns(rule: &Value) -> Vec<DamageEventPattern<'_>> {
    triggered_event_variants(&rule["event"])
        .into_iter()
        .filter_map(|event| damage_event_pattern(event).and_then(Result::ok))
        .collect()
}

impl GameEngine {
    fn damage_query_matches(
        &self,
        query: &Value,
        observer: &CardInstance,
        permanent: &CardInstance,
    ) -> bool {
        query.get("controller").is_none_or(|controller| {
            self.event_player_reference_matches(controller, observer, &permanent.controller)
        }) && query
            .get("where")
            .is_none_or(|filter| self.permanent_matches_effective_filter(permanent, filter))
    }

    fn damage_battlefield_object(&self, instance_id: &str) -> Option<&CardInstance> {
        self.permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                &self.state.players[player_index].battlefield[card_index]
            })
    }

    /// The one matcher of the damage family.
    pub(super) fn damage_event_matches(
        &self,
        pattern: &DamageEventPattern<'_>,
        record: &DamageEventRecord,
        observer: &CardInstance,
    ) -> bool {
        if record.amount <= 0 || pattern.combat.is_some_and(|combat| combat != record.combat) {
            return false;
        }
        if let Some(bound) = pattern.amount {
            let amount = if bound.recipient_total {
                self.recipient_event_damage(record)
            } else {
                i64::from(record.amount)
            };
            if !bound.admits(amount) {
                return false;
            }
        }
        let source_matches = match pattern.source {
            None => true,
            Some(DamageSourcePattern::Source) => observer.instance_id == record.source,
            Some(DamageSourcePattern::AttachedTo) => {
                observer.attached_to.as_deref() == Some(record.source.as_str())
            }
            Some(DamageSourcePattern::Permanents(query)) => {
                !(query["excludeSource"].as_bool() == Some(true)
                    && observer.instance_id == record.source)
                    && self
                        .damage_battlefield_object(&record.source)
                        .is_some_and(|source| self.damage_query_matches(query, observer, source))
            }
            Some(DamageSourcePattern::Objects(query)) => {
                !(query["excludeSource"].as_bool() == Some(true)
                    && observer.instance_id == record.source)
                    && query.get("controller").is_none_or(|relation| {
                        record
                            .source_controller
                            .as_deref()
                            .is_some_and(|controller| {
                                self.event_player_reference_matches(relation, observer, controller)
                            })
                    })
            }
            // The resolving spell is still on the stack while it deals its
            // damage (CR 608.2); an ability or a permanent never matches.
            Some(DamageSourcePattern::Spells(query)) => self
                .state
                .stack
                .iter()
                .find(|object| object.card.instance_id == record.source)
                .is_some_and(|spell| {
                    stack_object_is_spell(spell)
                        && query.get("controller").is_none_or(|relation| {
                            record
                                .source_controller
                                .as_deref()
                                .is_some_and(|controller| {
                                    self.event_player_reference_matches(
                                        relation, observer, controller,
                                    )
                                })
                        })
                        && query.get("where").is_none_or(|filter| {
                            matches_card_filter(
                                object_predicate::DefinitionView::new(&spell.card.definition),
                                filter,
                            )
                        })
                }),
        };
        source_matches
            && match (pattern.recipient, &record.recipient) {
                (DamageRecipientPattern::Any, _) => true,
                (DamageRecipientPattern::AnyPlayer, DamageRecipientRecord::Player(_)) => true,
                (DamageRecipientPattern::Player(relation), DamageRecipientRecord::Player(id)) => {
                    self.event_player_reference_matches(relation, observer, id)
                }
                (
                    DamageRecipientPattern::Permanents(query),
                    DamageRecipientRecord::Permanent(id),
                ) => self
                    .damage_battlefield_object(id)
                    .is_some_and(|permanent| self.damage_query_matches(query, observer, permanent)),
                (DamageRecipientPattern::Source, DamageRecipientRecord::Permanent(id)) => {
                    observer.instance_id == *id
                }
                (DamageRecipientPattern::AttachedTo, DamageRecipientRecord::Permanent(id)) => {
                    observer.attached_to.as_deref() == Some(id.as_str())
                }
                (
                    DamageRecipientPattern::ControlledBySourceController(filter),
                    DamageRecipientRecord::Permanent(id),
                ) => self.damage_battlefield_object(id).is_some_and(|damaged| {
                    damaged.controller == observer.controller
                        && self.permanent_matches_effective_filter(damaged, filter)
                }),
                _ => false,
            }
    }

    /// The damage the record's recipient was dealt in its simultaneous
    /// event, this record included; a record outside any event is its own.
    fn recipient_event_damage(&self, record: &DamageEventRecord) -> i64 {
        record
            .batch
            .and_then(|batch| {
                self.event_batches
                    .recipient_damage_total(batch, &record.recipient.total_key())
            })
            .unwrap_or(i64::from(record.amount))
    }

    /// Whether some damage pattern of `rule` in `group` matches `record`;
    /// returns whether the matching pattern aggregates the event.
    pub(super) fn rule_matches_damage_record(
        &self,
        rule: &Value,
        group: DamageGroup,
        record: &DamageEventRecord,
        observer: &CardInstance,
    ) -> Option<bool> {
        self.rule_damage_trigger_mode(rule, group, record, observer)
            .map(|mode| mode != DamageTriggerMode::PerRecord)
    }

    /// How the first damage pattern of `rule` in `group` matching `record`
    /// publishes its trigger.
    fn rule_damage_trigger_mode(
        &self,
        rule: &Value,
        group: DamageGroup,
        record: &DamageEventRecord,
        observer: &CardInstance,
    ) -> Option<DamageTriggerMode> {
        rule_damage_patterns(rule)
            .iter()
            .filter(|pattern| pattern.group == group)
            .find(|pattern| self.damage_event_matches(pattern, record, observer))
            .map(DamageEventPattern::mode)
    }

    /// The current simultaneous event (instruction, combat damage step).
    pub(super) fn current_damage_batch(&self) -> Option<u64> {
        self.event_batches.current_damage_batch()
    }

    /// A recipient-total trigger already published for this recipient in
    /// this event: its amount becomes the recipient's new total.
    fn merge_recipient_total_trigger(
        &mut self,
        observer: &CardInstance,
        rule: &Value,
        record: &DamageEventRecord,
        total: i64,
    ) -> bool {
        let Some(batch) = record.batch else {
            return false;
        };
        let (binding, recipient) = recipient_binding(&record.recipient);
        let mut merged = false;
        for pending in self.state.stack.iter_mut().filter(|object| {
            object.card.instance_id == observer.instance_id
                && object.ability_rule.as_ref() == Some(rule)
                && object
                    .decisions
                    .get(DAMAGE_EVENT_BATCH)
                    .and_then(Value::as_u64)
                    == Some(batch)
                && object.decisions.get(binding).and_then(Value::as_str) == Some(recipient)
        }) {
            pending
                .decisions
                .insert("damageAmount".to_string(), Value::from(total));
            merged = true;
        }
        merged
    }

    /// A source-batch trigger already published for this simultaneous event
    /// (and this recipient, when the pattern writes one): its amount grows
    /// by the new damage instead of triggering again. Damage outside any
    /// simultaneous event is its own event and never merges.
    fn merge_source_batch_damage_trigger(
        &mut self,
        observer: &CardInstance,
        rule: &Value,
        record: &DamageEventRecord,
        per_recipient: bool,
    ) -> bool {
        let Some(batch) = record.batch else {
            return false;
        };
        let (binding, recipient) = recipient_binding(&record.recipient);
        let mut merged = false;
        for pending in self.state.stack.iter_mut().filter(|object| {
            object.card.instance_id == observer.instance_id
                && object.ability_rule.as_ref() == Some(rule)
                && object
                    .decisions
                    .get(DAMAGE_EVENT_BATCH)
                    .and_then(Value::as_u64)
                    == Some(batch)
                && (!per_recipient
                    || object.decisions.get(binding).and_then(Value::as_str) == Some(recipient))
        }) {
            let total = pending
                .decisions
                .get("damageAmount")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + i64::from(record.amount);
            pending
                .decisions
                .insert("damageAmount".to_string(), Value::from(total));
            merged = true;
        }
        merged
    }

    /// An aggregated trigger already published for this source in this
    /// event: its amount grows by the new damage instead of triggering again.
    pub(super) fn merge_aggregated_damage_trigger(
        &mut self,
        observer: &CardInstance,
        rule: &Value,
        record: &DamageEventRecord,
    ) -> bool {
        let Some(batch) = record.batch else {
            return false;
        };
        // Every copy published for this event (trigger multipliers, CR
        // 603.2d) observes the same event and sees the same total.
        let mut merged = false;
        for pending in self.state.stack.iter_mut().filter(|object| {
            object.card.instance_id == observer.instance_id
                && object.ability_rule.as_ref() == Some(rule)
                && object
                    .decisions
                    .get(DAMAGE_EVENT_BATCH)
                    .and_then(Value::as_u64)
                    == Some(batch)
                && object
                    .decisions
                    .get("damageSourceId")
                    .and_then(Value::as_str)
                    == Some(record.source.as_str())
        }) {
            let total = pending
                .decisions
                .get("damageAmount")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + i64::from(record.amount);
            pending
                .decisions
                .insert("damageAmount".to_string(), Value::from(total));
            merged = true;
        }
        merged
    }

    /// Publishes one dealt-damage record to every matching battlefield
    /// observer (`damageDealtBySource` and generic `dealDamage` patterns).
    /// CR 603.2c, 603.7c: created triggers over a batch of damage sources
    /// (`this turn, whenever one or more creatures you control deal combat
    /// damage to one or more players`), one per simultaneous event (and
    /// recipient when the pattern writes one); a later record of the same
    /// event grows the published trigger's total.
    pub(super) fn publish_created_source_batch_damage_triggers(
        &mut self,
        record: &DamageEventRecord,
    ) {
        if record.amount <= 0 {
            return;
        }
        let triggers = self.take_created_triggers(|engine, observer, rule| {
            matches!(
                engine.rule_damage_trigger_mode(
                    rule,
                    DamageGroup::SourceObservers,
                    record,
                    observer
                ),
                Some(DamageTriggerMode::PerSourceBatch { .. })
            )
        });
        for (source, rule) in triggers {
            let per_recipient = rule_damage_patterns(&rule).iter().any(|pattern| {
                pattern.group == DamageGroup::SourceObservers
                    && pattern.mode()
                        == DamageTriggerMode::PerSourceBatch {
                            per_recipient: true,
                        }
            });
            if self.merge_source_batch_damage_trigger(&source, &rule, record, per_recipient) {
                continue;
            }
            let mut decisions =
                BTreeMap::from([("damageAmount".to_string(), Value::from(record.amount))]);
            if per_recipient {
                let (binding, recipient) = recipient_binding(&record.recipient);
                decisions.insert(binding.to_string(), Value::String(recipient.to_string()));
            }
            if let Some(batch) = record.batch {
                decisions.insert(DAMAGE_EVENT_BATCH.to_string(), Value::from(batch));
            }
            self.publish_triggered_ability(
                &source,
                rule,
                decisions,
                None,
                super::trigger_multiplicity::CapturedOccurrence::Live,
                super::trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(super) fn publish_damage_source_observers(&mut self, record: &DamageEventRecord) {
        if record.amount <= 0 {
            return;
        }
        // The recipient's total in this event, read by recipient-total
        // patterns (`is dealt 3 or more damage`).
        let total = match record.batch {
            Some(batch) => self.event_batches.add_recipient_damage(
                batch,
                &record.recipient.total_key(),
                i64::from(record.amount),
            ),
            None => i64::from(record.amount),
        };
        let mut triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|observer| {
                self.effective_rules(&observer)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.rule_active_for_source(observer, rule)
                    })
                    .filter_map(|rule| {
                        self.rule_damage_trigger_mode(
                            rule,
                            DamageGroup::SourceObservers,
                            record,
                            observer,
                        )
                        .map(|mode| (observer.clone(), rule.clone(), mode))
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        // The same record observed from a graveyard or the command zone
        // (CR 113.6), with the matcher of the battlefield observers.
        let card_zone_observers = self.card_zone_triggered_rules(|observer, rule| {
            self.rule_damage_trigger_mode(rule, DamageGroup::SourceObservers, record, observer)
                .is_some()
        });
        for (observer, rule) in card_zone_observers {
            if let Some(mode) = self.rule_damage_trigger_mode(
                &rule,
                DamageGroup::SourceObservers,
                record,
                &observer,
            ) {
                triggers.push((observer, rule, mode));
            }
        }
        if triggers.is_empty() {
            return;
        }
        // `that player` names a damaged player; `that creature` names a
        // damaged permanent, otherwise the damage source (as for the
        // established combat-damage observers).
        let mut decisions = BTreeMap::from([
            ("damageAmount".to_string(), Value::from(record.amount)),
            (
                "damageSourceId".to_string(),
                Value::String(record.source.clone()),
            ),
        ]);
        record_damage_source_controller(&mut decisions, record);
        match &record.recipient {
            DamageRecipientRecord::Player(player_id) => {
                decisions.insert(
                    "triggeringPlayerId".to_string(),
                    Value::String(player_id.clone()),
                );
                decisions.insert(
                    "triggeringPermanentId".to_string(),
                    Value::String(record.source.clone()),
                );
            }
            DamageRecipientRecord::Permanent(instance_id) => {
                decisions.insert(
                    "triggeringPermanentId".to_string(),
                    Value::String(instance_id.clone()),
                );
            }
        }
        for (observer, rule, mode) in triggers {
            let mut decisions = decisions.clone();
            bind_dealer_to_own_object(&mut decisions, &rule, record);
            let decisions = if let DamageTriggerMode::PerRecipientEvent { minimum } = mode {
                // The total crossed the minimum earlier in this event: the
                // published trigger sees the new total instead.
                if total - i64::from(record.amount) >= minimum {
                    self.merge_recipient_total_trigger(&observer, &rule, record, total);
                    continue;
                }
                // Several sources may share the total: only the recipient
                // and the amount are bound.
                let (binding, recipient) = recipient_binding(&record.recipient);
                let mut decisions = BTreeMap::from([
                    ("damageAmount".to_string(), Value::from(total)),
                    (binding.to_string(), Value::String(recipient.to_string())),
                ]);
                if let Some(batch) = record.batch {
                    decisions.insert(DAMAGE_EVENT_BATCH.to_string(), Value::from(batch));
                }
                decisions
            } else if let DamageTriggerMode::PerSourceBatch { per_recipient } = mode {
                // A later record of the same simultaneous event (and
                // recipient) grows the published trigger's total instead.
                if self.merge_source_batch_damage_trigger(&observer, &rule, record, per_recipient) {
                    continue;
                }
                // Several sources share the event: only the amount and the
                // recipient (when written) are bound.
                let mut decisions =
                    BTreeMap::from([("damageAmount".to_string(), Value::from(record.amount))]);
                if per_recipient {
                    let (binding, recipient) = recipient_binding(&record.recipient);
                    decisions.insert(binding.to_string(), Value::String(recipient.to_string()));
                }
                if let Some(batch) = record.batch {
                    decisions.insert(DAMAGE_EVENT_BATCH.to_string(), Value::from(batch));
                }
                decisions
            } else if mode == DamageTriggerMode::PerSourceEvent {
                if self.merge_aggregated_damage_trigger(&observer, &rule, record) {
                    continue;
                }
                // The whole event has no single recipient: only the source
                // and the (growing) amount are bound.
                let mut decisions = BTreeMap::from([
                    ("damageAmount".to_string(), Value::from(record.amount)),
                    (
                        "damageSourceId".to_string(),
                        Value::String(record.source.clone()),
                    ),
                    (
                        "triggeringPermanentId".to_string(),
                        Value::String(record.source.clone()),
                    ),
                ]);
                record_damage_source_controller(&mut decisions, record);
                if let Some(batch) = record.batch {
                    decisions.insert(DAMAGE_EVENT_BATCH.to_string(), Value::from(batch));
                }
                decisions
            } else {
                decisions
            };
            self.put_triggered_ability_on_stack_with_decisions(&observer, rule, decisions);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }
}

/// `Whenever a creature deals damage to NAME, destroy that creature`: the
/// damaged permanent is the ability's own object, so the one object the
/// event leaves to name is the permanent that dealt the damage (CR 120.1,
/// 608.2c). Every other pattern keeps the binding of its record.
pub(super) fn bind_dealer_to_own_object(
    decisions: &mut BTreeMap<String, Value>,
    rule: &Value,
    record: &DamageEventRecord,
) {
    let events = triggered_event_variants(&rule["event"]);
    if !events.is_empty()
        && events.iter().all(|event| {
            value_kind(event) == Some("damageDealtBySource")
                && matches!(
                    value_kind(&event["recipient"]),
                    Some("self" | "abilitySource")
                )
        })
    {
        decisions.insert(
            "triggeringPermanentId".to_string(),
            Value::String(record.source.clone()),
        );
    }
}

/// The decision under which a one-source damage record keeps that source's
/// controller as it dealt the damage (`that source's controller`, CR
/// 120.1, 608.2h). A record without a known controller binds nothing, so
/// its reader resolves to no player instead of a guessed one.
pub(super) const DAMAGE_SOURCE_CONTROLLER: &str = "damageSourceControllerId";

fn record_damage_source_controller(
    decisions: &mut BTreeMap<String, Value>,
    record: &DamageEventRecord,
) {
    if let Some(controller) = &record.source_controller {
        decisions.insert(
            DAMAGE_SOURCE_CONTROLLER.to_string(),
            Value::String(controller.clone()),
        );
    }
}

/// The binding naming a damaged recipient: `triggeringPlayerId` for a
/// player, `triggeringPermanentId` for a permanent.
fn recipient_binding(recipient: &DamageRecipientRecord) -> (&'static str, &str) {
    match recipient {
        DamageRecipientRecord::Player(id) => ("triggeringPlayerId", id),
        DamageRecipientRecord::Permanent(id) => ("triggeringPermanentId", id),
    }
}
