//! The producers of a cost-paid object read that are not a cost of the
//! reading rule itself (CR 608.2c, 608.2h).
//!
//! `the sacrificed creature`, `the discarded card` and their properties are
//! read symbolically while an ability is parsed (`cost_paid_object.rs`,
//! `sentence_condition.rs`). Card composition binds each read to exactly one
//! producer (`contextual_binding.rs`). Besides an own cost, two producers
//! exist:
//!
//! ```text
//! SourceCost := own cost "discard this card"              (transmute, CR 702.53a)
//!   -> the discarded card is the ability's source card: reads become the
//!      source's (`self`, `powerOf self`, `toughnessOf self`)
//! EffectStep := an earlier step of the rule's own program  (CR 608.2c)
//!   Sacrifice : sacrificePermanents(count 1) | sacrificePermanent
//!             | optionalPayCostPerformEffects(cost sacrificePermanent)
//!   Discard   : discardCards(count 1, one player)
//!             | optionalPayCostPerformEffects(cost discardCard)
//!   -> the step records the object it moved (`bind` / `bindPaidObject`)
//!      and every read becomes that bound object, read as last known
//!      information (`bound_object_numeric_read`, CR 608.2h)
//! ```
//!
//! A step covers a read when the read follows it in the same instruction
//! list, or lies in the outcome the step's own performance gates (`If you
//! do`, `When you do`: `onPerformed`, the paid cost's `effects`). A declined
//! outcome observes no moved object and is never covered. Exactly one step
//! must cover every read of the group and no other step of the same action
//! may cover any of them; otherwise the read stays unbound and composition
//! rejects it (never a zero, never a guessed object).
use serde_json::{Value, json};

use super::{CostObjectProducer, NESTED_RULE_KEYS, is_costed_rule};

/// What a read restates of the produced object, by the cost field that
/// would have recorded it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadShape {
    /// The object itself (`If the sacrificed creature was a Hamster`).
    Object,
    /// A numeric characteristic of it (`the sacrificed creature's power`).
    Numeric(&'static str),
}

fn read_shape(field: &str) -> Option<ReadShape> {
    match field {
        "bindObjectAs" => Some(ReadShape::Object),
        "bindPowerAs" => Some(ReadShape::Numeric("powerOf")),
        "bindToughnessAs" => Some(ReadShape::Numeric("toughnessOf")),
        "bindManaValueAs" => Some(ReadShape::Numeric("manaValueOf")),
        _ => None,
    }
}

/// One step of a JSON path.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Key(String),
    Index(usize),
}

type Path = Vec<Step>;

/// The paths of every `decisionResult` read of one of `ids` in `value`,
/// outside the costed rules it carries (their reads name their own costs).
fn collect_reads(value: &Value, ids: &[&str], path: &mut Path, reads: &mut Vec<Path>) {
    if value["kind"].as_str() == Some("decisionResult")
        && value["decisionId"]
            .as_str()
            .is_some_and(|id| ids.contains(&id))
    {
        reads.push(path.clone());
        return;
    }
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(Step::Index(index));
                collect_reads(item, ids, path, reads);
                path.pop();
            }
        }
        Value::Object(fields) => {
            for (key, child) in fields {
                if NESTED_RULE_KEYS.contains(&key.as_str()) && is_costed_rule(child) {
                    continue;
                }
                path.push(Step::Key(key.clone()));
                if NESTED_RULE_KEYS.contains(&key.as_str()) && child.is_array() {
                    // A carried rule list: skip each costed member.
                    for (index, item) in child.as_array().into_iter().flatten().enumerate() {
                        if is_costed_rule(item) {
                            continue;
                        }
                        path.push(Step::Index(index));
                        collect_reads(item, ids, path, reads);
                        path.pop();
                    }
                } else {
                    collect_reads(child, ids, path, reads);
                }
                path.pop();
            }
        }
        _ => {}
    }
}

fn value_at_mut<'a>(root: &'a mut Value, path: &[Step]) -> Option<&'a mut Value> {
    let mut current = root;
    for step in path {
        current = match step {
            Step::Key(key) => current.get_mut(key.as_str())?,
            Step::Index(index) => current.get_mut(*index)?,
        };
    }
    Some(current)
}

fn value_at<'a>(root: &'a Value, path: &[Step]) -> Option<&'a Value> {
    let mut current = root;
    for step in path {
        current = match step {
            Step::Key(key) => current.get(key.as_str())?,
            Step::Index(index) => current.get(*index)?,
        };
    }
    Some(current)
}

/// The object an effect step moves out of its zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepAction {
    Sacrifice,
    Discard,
}

impl StepAction {
    fn of(producer: CostObjectProducer) -> Option<Self> {
        match producer {
            CostObjectProducer::Sacrifice => Some(Self::Sacrifice),
            CostObjectProducer::DiscardOne | CostObjectProducer::DiscardChosen => {
                Some(Self::Discard)
            }
            CostObjectProducer::TapChosen
            | CostObjectProducer::ExileChosenCard
            | CostObjectProducer::RevealChosenCard => None,
        }
    }
}

/// A player reference that names one fixed player for the whole step: the
/// source's controller or owner, or a chosen target player. A population
/// (`each opponent`) or a per-player iteration variable (`Each player
/// discards a card`, a `boundValue` of `forEachPlayer`) moves one object per
/// player, which is no single produced object.
fn singular_player(player: &Value) -> bool {
    matches!(
        player["kind"].as_str(),
        Some("controllerOf" | "ownerOf" | "chosenTarget")
    )
}

fn exactly_one(count: &Value) -> bool {
    count["kind"].as_str() == Some("integer") && count["value"].as_i64() == Some(1)
}

/// Whether the effect `action` moves exactly one object of `kind` and
/// records it under its `bind`.
fn moves_one_object(action: &Value, kind: StepAction) -> bool {
    match (kind, action["kind"].as_str()) {
        (StepAction::Sacrifice, Some("sacrificePermanents")) => {
            exactly_one(&action["count"])
                && singular_player(&action["player"])
                && action.get("minimum").is_none()
                && action.get("maximum").is_none()
        }
        (StepAction::Sacrifice, Some("sacrificePermanent")) => true,
        (StepAction::Discard, Some("discardCards")) => {
            exactly_one(&action["count"])
                && action.get("cards").is_none()
                && singular_player(&action["player"])
        }
        _ => false,
    }
}

/// Whether the resolution cost `cost` (`you may sacrifice a creature`, `you
/// may discard a card`) moves exactly one object of `kind`; its payment
/// records that object under the step's `bindPaidObject`.
fn cost_moves_one_object(cost: &Value, kind: StepAction) -> bool {
    match (kind, cost["kind"].as_str()) {
        (StepAction::Sacrifice, Some("sacrificePermanent")) => true,
        (StepAction::Discard, Some("discardCard")) => true,
        _ => false,
    }
}

/// Where a producing step records its object.
#[derive(Clone, Debug, PartialEq, Eq)]
enum RecordSlot {
    /// The `bind` field of the action at this path.
    ActionBind(Path),
    /// The `bindPaidObject` field of the paying step at this path.
    PaidObject(Path),
}

/// One producing step: an element of an instruction list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Producer {
    list: Path,
    index: usize,
    /// The outcome keys of the step that observe its performance.
    outcomes: &'static [&'static str],
    slot: RecordSlot,
}

impl Producer {
    /// Whether the read at `read` follows this step in its instruction
    /// list or lies in an outcome its own performance gates.
    fn covers(&self, read: &[Step]) -> bool {
        let depth = self.list.len();
        if read.len() <= depth || read[..depth] != self.list[..] {
            return false;
        }
        match &read[depth] {
            Step::Index(index) if *index > self.index => true,
            Step::Index(index) if *index == self.index => matches!(
                read.get(depth + 1),
                Some(Step::Key(key)) if self.outcomes.contains(&key.as_str())
            ),
            _ => false,
        }
    }
}

/// The producing step `element` (at `list[index]`) is, if any.
fn step_producer(element: &Value, list: &Path, index: usize, kind: StepAction) -> Option<Producer> {
    let mut at = list.clone();
    at.push(Step::Index(index));
    match element["kind"].as_str() {
        // `Sacrifice a creature. When you do, ...`, `you may sacrifice a
        // creature. If you do, ...`: the wrapped instruction's performance
        // gates `onPerformed`.
        Some("performAction" | "optionalAction") => moves_one_object(&element["action"], kind)
            .then(|| {
                let mut action = at.clone();
                action.push(Step::Key("action".to_string()));
                Producer {
                    list: list.clone(),
                    index,
                    outcomes: &["onPerformed"],
                    slot: RecordSlot::ActionBind(action),
                }
            }),
        // `you may sacrifice another nonland permanent. If you do, ...`: a
        // resolution cost whose payment gates `effects`.
        Some("optionalPayCostPerformEffects") => cost_moves_one_object(&element["cost"], kind)
            .then(|| Producer {
                list: list.clone(),
                index,
                outcomes: &["effects"],
                slot: RecordSlot::PaidObject(at.clone()),
            }),
        _ => moves_one_object(element, kind).then(|| Producer {
            list: list.clone(),
            index,
            outcomes: &[],
            slot: RecordSlot::ActionBind(at.clone()),
        }),
    }
}

/// Every producing step of `kind` in `value`, outside the costed rules it
/// carries.
fn collect_producers(value: &Value, kind: StepAction, path: &mut Path, found: &mut Vec<Producer>) {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                if let Some(producer) = step_producer(item, path, index, kind) {
                    found.push(producer);
                }
                path.push(Step::Index(index));
                collect_producers(item, kind, path, found);
                path.pop();
            }
        }
        Value::Object(fields) => {
            for (key, child) in fields {
                let carried = NESTED_RULE_KEYS.contains(&key.as_str());
                if carried && is_costed_rule(child) {
                    continue;
                }
                path.push(Step::Key(key.clone()));
                if carried && let Some(rules) = child.as_array() {
                    // A carried rule list: a costed member pays its own.
                    for (index, item) in rules.iter().enumerate() {
                        if is_costed_rule(item) {
                            continue;
                        }
                        path.push(Step::Index(index));
                        collect_producers(item, kind, path, found);
                        path.pop();
                    }
                } else {
                    collect_producers(child, kind, path, found);
                }
                path.pop();
            }
        }
        _ => {}
    }
}

/// Every `bind`-like binding name already used in `value`.
fn used_binding(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, child)| {
            (matches!(key.as_str(), "bind" | "bindPaidObject" | "id" | "binding")
                && child.as_str() == Some(name))
                || used_binding(child, name)
        }),
        Value::Array(items) => items.iter().any(|item| used_binding(item, name)),
        _ => false,
    }
}

/// A binding name of `prefix` no field of `rule` uses yet.
fn fresh_binding(rule: &Value, prefix: &str) -> String {
    (0..)
        .map(|index| format!("{prefix}:{index}"))
        .find(|name| !used_binding(rule, name))
        .expect("an unused binding name")
}

/// The binding the producer records its object under, installed when the
/// step records none yet.
fn install_record(rule: &mut Value, producer: &Producer) -> Option<String> {
    let (path, field, prefix) = match &producer.slot {
        RecordSlot::ActionBind(path) => (path, "bind", "effectStepObject"),
        RecordSlot::PaidObject(path) => (path, "bindPaidObject", "resolutionCostPaidObject"),
    };
    if let Some(existing) = value_at(rule, path)?.get(field).and_then(Value::as_str) {
        return Some(existing.to_string());
    }
    let name = fresh_binding(rule, prefix);
    let step = value_at_mut(rule, path)?;
    step.as_object_mut()?
        .insert(field.to_string(), Value::String(name.clone()));
    Some(name)
}

/// Whether the read at `read` is the tested object of an object condition
/// (`objectMatchesFilter.object`).
fn is_condition_object(rule: &Value, read: &[Step]) -> bool {
    match read.split_last() {
        Some((Step::Key(key), parent)) if key == "object" => value_at(rule, parent)
            .is_some_and(|parent| parent["kind"].as_str() == Some("objectMatchesFilter")),
        _ => false,
    }
}

/// The reference a read of the step's object becomes. An object condition
/// tests the bound collection of at most one object (`objectMatchesFilter`
/// over `boundObjects`, which a reflexive ability inherits as the recorded
/// object list, CR 603.12); every other reader names the one bound object.
fn bound_read(shape: ReadShape, binding: &str, condition_object: bool) -> Value {
    let object = if condition_object {
        json!({ "kind": "boundObjects", "binding": binding })
    } else {
        json!({ "kind": "singleBoundObject", "binding": binding })
    };
    match shape {
        ReadShape::Object => object,
        ReadShape::Numeric(kind) => json!({ "kind": kind, "object": object }),
    }
}

/// Binds the reads `fields` (binding, recording field) of `rule` to the one
/// earlier effect step of the rule's own program that moved the object
/// (CR 608.2c, 608.2h). Returns whether every read was bound; on `false`
/// the rule is unchanged.
pub(super) fn bind_effect_step_reads(
    rule: &mut Value,
    producer: CostObjectProducer,
    fields: &[(&str, &str)],
) -> bool {
    let Some(kind) = StepAction::of(producer) else {
        return false;
    };
    let mut shapes = Vec::with_capacity(fields.len());
    for (binding, field) in fields {
        let Some(shape) = read_shape(field) else {
            return false;
        };
        shapes.push((*binding, shape));
    }
    let ids = fields
        .iter()
        .map(|(binding, _)| *binding)
        .collect::<Vec<_>>();
    let mut reads = Vec::new();
    collect_reads(rule, &ids, &mut Vec::new(), &mut reads);
    if reads.is_empty() {
        return false;
    }
    let mut producers = Vec::new();
    collect_producers(rule, kind, &mut Vec::new(), &mut producers);
    let covering = producers
        .iter()
        .filter(|producer| reads.iter().all(|read| producer.covers(read)))
        .collect::<Vec<_>>();
    let [chosen] = covering.as_slice() else {
        return false;
    };
    // Another step of the same action nearer to some read competes with
    // the chosen one: the restated object is ambiguous.
    if producers
        .iter()
        .any(|other| other != *chosen && reads.iter().any(|read| other.covers(read)))
    {
        return false;
    }
    let chosen = (*chosen).clone();
    let planned = reads
        .iter()
        .map(|read| {
            let id = value_at(rule, read)
                .and_then(|value| value["decisionId"].as_str())
                .unwrap_or_default();
            let shape = shapes
                .iter()
                .find(|(binding, _)| *binding == id)
                .map(|(_, shape)| *shape);
            (read.clone(), shape, is_condition_object(rule, read))
        })
        .collect::<Vec<_>>();
    if planned.iter().any(|(_, shape, _)| shape.is_none()) {
        return false;
    }
    let Some(binding) = install_record(rule, &chosen) else {
        return false;
    };
    for (read, shape, condition_object) in planned {
        let Some(shape) = shape else { continue };
        if let Some(target) = value_at_mut(rule, &read) {
            *target = bound_read(shape, &binding, condition_object);
        }
    }
    true
}

/// `Discard this card: Search your library for a card with the same mana
/// value as the discarded card` (transmute, CR 702.53a): the rule's one
/// discard cost whose card is its own source produced the discarded card,
/// which is that source card in its new zone (CR 400.7 makes it a new
/// object, not another card; its characteristics are unchanged). The reads
/// become the source's object and printed power or toughness. A mana-value
/// read of the source keeps its failure: no runtime reader of the source's
/// mana value outside the battlefield is certified here. Returns whether
/// every read was bound; on `false` the rule is unchanged.
pub(super) fn bind_source_discard_reads(
    rule: &mut Value,
    producer: CostObjectProducer,
    fields: &[(&str, &str)],
) -> bool {
    if StepAction::of(producer) != Some(StepAction::Discard) {
        return false;
    }
    let source_discards = rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|cost| {
            cost["kind"].as_str() == Some("discardCard")
                && cost["card"]["kind"].as_str() == Some("self")
        })
        .count();
    if source_discards != 1 {
        return false;
    }
    let mut rewrites = Vec::with_capacity(fields.len());
    for (binding, field) in fields {
        let value = match read_shape(field) {
            Some(ReadShape::Object) => json!({ "kind": "self" }),
            Some(ReadShape::Numeric(kind @ ("powerOf" | "toughnessOf"))) => {
                json!({ "kind": kind, "object": { "kind": "self" } })
            }
            _ => return false,
        };
        rewrites.push((*binding, value));
    }
    for (binding, value) in rewrites {
        super::rewrite_own_decision_read(rule, binding, &value);
    }
    true
}
