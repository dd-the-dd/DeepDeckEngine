//! Lowering of effect-created rule ranges (CR 603.7, 614.1a). A governed
//! range is lowered like any other action, then moved into the rule the
//! resolving effect creates: a delayed step trigger, a delayed event trigger
//! or a replacement. A delayed trigger performs its actions later, so it may
//! only read results that the program bound before it, the objects and
//! players it captured when it was created, and its own event; it must not
//! expose results to later actions.
use std::collections::BTreeSet;

use super::*;

/// References whose meaning is fixed when the original ability resolves and
/// that no delayed trigger can capture: a plural declaration, the creating
/// event's destination zone and its quantity.
const UNTRANSPORTED_REFERENCES: &[&str] = &[
    "chosenTargets",
    "triggeringDestination",
    "eventObject",
    "eventQuantity",
];

/// Single objects a delayed trigger captures with their identity when it is
/// created (CR 603.7c): it then acts on them only while each is still the
/// same object (CR 400.7).
const CAPTURED_OBJECT_REFERENCES: &[&str] = &[
    "chosenTarget",
    "chosenObject",
    "triggeringPermanent",
    "observedEventObject",
];

/// Players a delayed trigger captures when it is created.
const CAPTURED_PLAYER_REFERENCES: &[&str] = &["triggeringPlayer"];

/// Which references of a delayed range denote the delayed trigger's own
/// event rather than an event of the ability that created it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EventScope {
    /// A step trigger has no event object (CR 603.7a).
    Step,
    /// The followed object's departure binds the departed object.
    Departure,
    /// A cast record binds its spell and caster.
    SpellCast,
    /// An occurrence of the shared event clause binds every event reference
    /// a printed trigger of that event binds (CR 603.7d-e); the source of
    /// the created trigger is the source of the ability that created it.
    Occurrence,
}

/// The amounts the runtime records with a triggering occurrence, read by a
/// created trigger as its own event's quantity (`that much`).
const OCCURRENCE_DECISIONS: &[&str] = &[
    "damageAmount",
    "lifeGainedAmount",
    "lifeLostAmount",
    "counterCount",
];

impl EventScope {
    fn own_event_reference(self, kind: &str) -> bool {
        match self {
            Self::Step => false,
            Self::Departure => kind == "triggeringPermanent",
            Self::SpellCast => matches!(kind, "triggeringStackObject" | "triggeringPlayer"),
            Self::Occurrence => {
                kind.starts_with("triggering")
                    || matches!(
                        kind,
                        "eventObject" | "eventQuantity" | "observedEventObject"
                    )
            }
        }
    }

    /// The source of a created occurrence trigger is the creating ability's
    /// source (CR 603.7d): `self` is read live, never captured.
    fn captures_self(self) -> bool {
        self != Self::Occurrence
    }

    fn own_event_decision(self, decision: &str) -> bool {
        self == Self::Occurrence && OCCURRENCE_DECISIONS.contains(&decision)
    }
}

/// The X announced for the resolving spell or ability (CR 107.3a).
const ANNOUNCED_X_DECISION: &str = "xValue";

/// Whether the runtime fixes the announced X as it creates this trigger
/// (`copy that spell X times`, CR 107.3, 603.7c): the X of the spell that
/// created the trigger, never one of the event that wakes it.
fn fixes_announced_x(rule: &EffectCreatedRuleNode) -> bool {
    match rule {
        EffectCreatedRuleNode::Step(_) => true,
        EffectCreatedRuleNode::Trigger(trigger) => {
            matches!(trigger.event, DelayedTriggerEventNode::NextSpellCast { .. })
        }
        EffectCreatedRuleNode::Replacement(_) | EffectCreatedRuleNode::NextDamage(_) => false,
    }
}

/// The references one delayed range captures, in first-read order.
struct Captures {
    prefix: String,
    references: Vec<(Value, String)>,
    untransported: Option<String>,
}

impl Captures {
    fn new(first_effect: usize) -> Self {
        Self {
            prefix: format!("delayedCapture{first_effect}_"),
            references: Vec::new(),
            untransported: None,
        }
    }

    /// One capture per distinct reference.
    fn binding_for(&mut self, reference: Value) -> String {
        if let Some((_, binding)) = self
            .references
            .iter()
            .find(|(captured, _)| *captured == reference)
        {
            return binding.clone();
        }
        let binding = format!("{}{}", self.prefix, self.references.len());
        self.references.push((reference, binding.clone()));
        binding
    }

    fn names(&self) -> BTreeSet<String> {
        self.references
            .iter()
            .map(|(_, binding)| binding.clone())
            .collect()
    }

    fn lowered(&self) -> Value {
        Value::Array(
            self.references
                .iter()
                .map(|(reference, binding)| json!({"binding": binding, "reference": reference}))
                .collect(),
        )
    }
}

/// `self` that names the delayed trigger's source rather than an operand:
/// a damage source, an attachment, or the object of `its controller/owner`
/// (CR 603.7d-e: the delayed trigger has the same source and controller).
fn source_position(key: Option<&str>, parent: Option<&str>) -> bool {
    matches!(key, Some("source" | "attachment"))
        || (key == Some("object") && matches!(parent, Some("controllerOf" | "ownerOf")))
}

/// Replaces every captured reference by the binding the delayed trigger
/// reads at resolution and records the references no trigger can capture.
fn capture_references(
    value: &mut Value,
    key: Option<&str>,
    parent: Option<&str>,
    scope: EventScope,
    own_targets: &BTreeSet<String>,
    captures: &mut Captures,
) {
    let kind = value.get("kind").and_then(Value::as_str).map(str::to_owned);
    if let Some(kind) = kind.as_deref()
        && !scope.own_event_reference(kind)
        && !reads_own_target(value, own_targets)
    {
        let captured = CAPTURED_OBJECT_REFERENCES.contains(&kind)
            || CAPTURED_PLAYER_REFERENCES.contains(&kind)
            || (kind == "self" && scope.captures_self() && !source_position(key, parent));
        if captured {
            let binding = captures.binding_for(value.clone());
            *value = json!({"kind": "boundValue", "id": binding});
            return;
        }
        // The creating event's spell is gone when a step wakes the trigger.
        if UNTRANSPORTED_REFERENCES.contains(&kind)
            || (scope == EventScope::Step && kind == "triggeringStackObject")
        {
            captures
                .untransported
                .get_or_insert_with(|| kind.to_string());
        }
    }
    match value {
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| capture_references(item, key, parent, scope, own_targets, captures)),
        Value::Object(object) => {
            for (child_key, child) in object.iter_mut() {
                capture_references(
                    child,
                    Some(child_key.as_str()),
                    kind.as_deref(),
                    scope,
                    own_targets,
                    captures,
                );
            }
        }
        _ => {}
    }
}

/// A declared target of the created trigger itself: chosen when the
/// trigger is put on the stack (CR 603.3d), never captured.
fn reads_own_target(value: &Value, own_targets: &BTreeSet<String>) -> bool {
    matches!(
        value.get("kind").and_then(Value::as_str),
        Some("chosenTarget" | "chosenTargets")
    ) && value
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| own_targets.contains(id))
}

fn mentions_own_target(value: &Value, own_targets: &BTreeSet<String>) -> bool {
    reads_own_target(value, own_targets)
        || match value {
            Value::Array(items) => items
                .iter()
                .any(|item| mentions_own_target(item, own_targets)),
            Value::Object(object) => object
                .values()
                .any(|child| mentions_own_target(child, own_targets)),
            _ => false,
        }
}

/// Whether the action at `effect_index` of a sequence is an action of a
/// created trigger whose event is the departure of an object the program
/// followed (`When that creature dies this turn, ...`, CR 603.7c). Its card
/// pronoun then names that trigger's event card (CR 400.7, 603.10a).
pub(super) fn departure_frame_contains(frames: &[DelayedFrameNode], effect_index: usize) -> bool {
    frames.iter().any(|frame| {
        frame.first_effect <= effect_index
            && effect_index < frame.end_effect
            && matches!(
                frame.rule,
                EffectCreatedRuleNode::Trigger(EmbeddedDelayedTriggerNode {
                    event: DelayedTriggerEventNode::BoundObjectDeparture { .. },
                    ..
                })
            )
    })
}

/// The last-known characteristics of a departed event object that its
/// departure record carries (CR 608.2h, 603.10a): its power and toughness
/// as it last existed on the battlefield.
const DEPARTED_OBJECT_LKI_READS: &[&str] = &["powerOf", "toughnessOf"];

/// True when an action uses the event object other than as the object of
/// `its controller` / `its owner` or as the object of a last-known
/// characteristic read (`equal to its power`).
fn operates_on_event_object(value: &Value, parent: Option<&str>) -> bool {
    match value {
        Value::Array(items) => items
            .iter()
            .any(|item| operates_on_event_object(item, parent)),
        Value::Object(object) => {
            let kind = object.get("kind").and_then(Value::as_str);
            if kind == Some("triggeringPermanent") {
                return !parent.is_some_and(|parent| {
                    matches!(parent, "controllerOf" | "ownerOf")
                        || DEPARTED_OBJECT_LKI_READS.contains(&parent)
                });
            }
            object
                .values()
                .any(|child| operates_on_event_object(child, kind))
        }
        _ => false,
    }
}

/// True when every declared target a value reads was declared by an action
/// before the created rule.
fn targets_declared_before(value: &Value, declared: &BTreeSet<&str>) -> bool {
    match value {
        Value::Array(items) => items
            .iter()
            .all(|item| targets_declared_before(item, declared)),
        Value::Object(object) => {
            let kind = object.get("kind").and_then(Value::as_str);
            if matches!(kind, Some("chosenTarget" | "chosenTargets")) {
                return object
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| declared.contains(id));
            }
            object
                .values()
                .all(|child| targets_declared_before(child, declared))
        }
        _ => true,
    }
}

/// Replaces each occurrence of `from` by `to`.
fn replace_reference(value: &mut Value, from: &Value, to: &Value) {
    if value == from {
        *value = to.clone();
        return;
    }
    match value {
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| replace_reference(item, from, to)),
        Value::Object(object) => object
            .values_mut()
            .for_each(|child| replace_reference(child, from, to)),
        _ => {}
    }
}

#[derive(Default)]
struct BindingUse {
    produced: BTreeSet<String>,
    read: BTreeSet<String>,
    decisions_read: BTreeSet<String>,
}

fn scan(value: &Value, uses: &mut BindingUse) {
    match value {
        Value::Array(values) => values.iter().for_each(|nested| scan(nested, uses)),
        Value::Object(object) => {
            let kind = object.get("kind").and_then(Value::as_str);
            // `bind` names an action's result; `bindAs` names the player or
            // object a choice binds for later readers.
            for key in ["bind", "bindAs"] {
                if let Some(bind) = object.get(key).and_then(Value::as_str) {
                    uses.produced.insert(bind.to_string());
                }
            }
            match kind {
                // Every resolution choice (`chooseCards`, `choosePermanents`,
                // `choosePlayers`, ...) produces the decision its `id` names.
                Some(kind) if kind == "bind" || kind.starts_with("choose") => {
                    if let Some(id) = object.get("id").and_then(Value::as_str) {
                        uses.produced.insert(id.to_string());
                    }
                }
                Some("boundObjects" | "singleBoundObject" | "boundObject") => {
                    if let Some(binding) = object.get("binding").and_then(Value::as_str) {
                        uses.read.insert(binding.to_string());
                    }
                }
                Some("boundValue") => {
                    if let Some(id) = object.get("id").and_then(Value::as_str) {
                        uses.read.insert(id.to_string());
                    }
                }
                Some("decisionResult") => {
                    if let Some(id) = object.get("decisionId").and_then(Value::as_str) {
                        uses.decisions_read.insert(id.to_string());
                    }
                }
                _ => {}
            }
            object.values().for_each(|nested| scan(nested, uses));
        }
        _ => {}
    }
}

fn binding_use(values: &[Value]) -> BindingUse {
    let mut uses = BindingUse::default();
    values.iter().for_each(|value| scan(value, &mut uses));
    uses
}

/// The IR of the object a created rule follows: a declared target the
/// program bound earlier (CR 603.7c, 614.1a).
fn followed_object(
    cursor: &OracleTokenCursor<'_>,
    object: PermanentEffectReference,
    target_bindings: &[(TargetBinding, String)],
) -> Result<Value, EffectSequenceLoweringFailure> {
    match object {
        PermanentEffectReference::Target(_) => {
            lower_bound_permanent_reference(cursor, object, target_bindings)
                .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)
        }
        _ => Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.fail("a declared target as the object the created rule follows"),
        )),
    }
}

/// `If OBJECT would die this turn, exile it instead.` / `If OBJECT would
/// leave the battlefield, exile it instead [of putting it anywhere else].`
/// (CR 614.1a): the range is exactly the replacing exile of the followed
/// object.
fn lower_created_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    replacement: &CreatedReplacementNode,
    target_bindings: &[(TargetBinding, String)],
    governed: &[Value],
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.created-replacement.instead");
    cursor.require(
        replacement.instead,
        "a replacement action closed by `instead`",
    )?;
    let object = match replacement.object {
        // The permanent a move of the same program put onto the battlefield
        // (CR 400.7): the move binds it before the replacement is created.
        PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield)
            if replacement.event == ObjectDeparture::LeavesBattlefield =>
        {
            lower_bound_permanent_reference(cursor, replacement.object, target_bindings)
                .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?
        }
        _ => followed_object(cursor, replacement.object, target_bindings)?,
    };
    cursor.enter("lower.created-replacement.action");
    let exile = json!({"kind": "exilePermanent", "permanent": object.clone()});
    cursor.require(
        governed.len() == 1 && governed[0] == exile,
        "exactly one exile of the object that would die or leave as the replacing action",
    )?;
    cursor.enter("lower.created-replacement.event");
    match (replacement.event, replacement.lifetime) {
        (ObjectDeparture::Dies, Some(CreatedRuleLifetime::ThisTurn)) => Ok(json!({
            "kind": "installDeathExileReplacement",
            "object": object,
            "duration": {"kind": "untilEndOfCurrentTurn"},
        })),
        // It applies to that object for as long as it is that object; a
        // new object after a zone change is not followed (CR 400.7).
        (ObjectDeparture::LeavesBattlefield, None) => Ok(json!({
            "kind": "installLeaveBattlefieldExileReplacement",
            "object": object,
        })),
        _ => Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(
            "a death replacement lasting this turn or an unbounded leave-the-battlefield replacement",
        ))),
    }
}

/// Moves each governed range into the rule its frame creates. Ranges run
/// last to first so earlier action positions stay valid; later positions are
/// shifted.
pub(super) fn apply_delayed_frames(
    cursor: &mut OracleTokenCursor<'_>,
    frames: &[DelayedFrameNode],
    conditionals: &[SentenceConditionalNode],
    iterations: &[IterationFrameNode],
    conditions: &mut [Option<Value>],
    target_bindings: &[(TargetBinding, String)],
    inherited_bindings: &BTreeSet<String>,
    action_starts: &mut [(usize, usize)],
    decisions: &mut Vec<Value>,
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    let mut frames = frames.to_vec();
    frames.sort_by_key(|frame| std::cmp::Reverse(frame.first_effect));
    for mut frame in frames {
        frame.end_effect =
            result_reader_end(&frame, conditionals, iterations, action_starts, effects);
        let from = action_starts[frame.first_effect].0;
        let to = action_starts[frame.end_effect].0;
        let decisions_from = action_starts[frame.first_effect].1;
        let decisions_to = action_starts[frame.end_effect].1;
        cursor.enter("lower.delayed.actions");
        cursor.require(from < to, "delayed actions that lower to executable steps")?;
        let mut delayed = effects[from..to].to_vec();
        let own_declarations = &decisions[decisions_from..decisions_to];
        let intervening = intervening_condition(cursor, &frame, conditionals, conditions)?;
        let install = if let EffectCreatedRuleNode::Replacement(replacement) = &frame.rule {
            // A replacement is created now and acts on the current object;
            // it captures nothing.
            lower_created_replacement(cursor, replacement, target_bindings, &delayed)?
        } else if let EffectCreatedRuleNode::NextDamage(shield) = &frame.rule {
            let mut install = lower_next_damage_shield(cursor, shield, &delayed)?;
            if let Some(rider) = &frame.rider {
                cursor.enter("lower.next-damage.rider");
                cursor.require(
                    install.get("redirectTo").is_none(),
                    "an additional effect of a prevention, not of a redirection",
                )?;
                install["rider"] = lower_prevention_rider(cursor, &rider.0)?;
            }
            install
        } else {
            lower_delayed_trigger(
                cursor,
                &frame,
                target_bindings,
                inherited_bindings,
                own_declarations,
                intervening,
                &mut delayed,
                &effects[..from],
                &effects[to..],
            )?
        };
        // The created trigger declares its own targets (CR 603.3d): they
        // leave the declaration of the ability that created it.
        let moved_declarations = if install.get("declaration").is_some() {
            decisions_to - decisions_from
        } else {
            0
        };
        if moved_declarations > 0 {
            decisions.drain(decisions_from..decisions_to);
        }
        effects.splice(from..to, [install]);
        for start in action_starts.iter_mut() {
            if start.0 >= to {
                start.0 = start.0 - (to - from) + 1;
            } else if start.0 > from {
                start.0 = from;
            }
            if start.1 >= decisions_to {
                start.1 -= moved_declarations;
            } else if start.1 > decisions_from {
                start.1 = decisions_from;
            }
        }
    }
    // `prevent that damage` names the damage of a created rule's event; no
    // other sentence supplies one.
    cursor.enter("lower.next-damage.event-damage");
    cursor.require(
        !effects.iter().any(reads_event_damage),
        "`prevent that damage` inside a created next-damage rule",
    )?;
    Ok(())
}

/// The delayed step frame of an outcome producer whose outcome belongs to the
/// created trigger: the frame governs the whole final sentence of `producer`
/// (`At the beginning of the next end step, you may pay {2}.`) and has no
/// intervening `if`. The outcome sentence (`If you do|don't, ...`) restates
/// that delayed instruction, so it is performed by the delayed trigger when
/// that instruction is (CR 603.7, 608.2c). Returns the frame's first action.
pub(in crate::oracle::canonical) fn outcome_delayed_step_frame(
    producer: &EffectSequenceNode,
) -> Option<usize> {
    producer
        .delayed
        .iter()
        .find(|frame| {
            frame.whole_sentence
                && frame.end_effect == producer.effects.len()
                && frame.intervening.is_none()
                && matches!(frame.rule, EffectCreatedRuleNode::Step(_))
        })
        .map(|frame| frame.first_effect)
}

/// Moves a lowered outcome block into the delayed step trigger whose
/// instruction it observes (`outcome_delayed_step_frame`). The trigger's
/// actions become the whole outcome program; the outcome sentences, lowered
/// outside the frame, capture the objects and players they read exactly as
/// the delayed instruction does (CR 603.7c), and may read only results
/// bound before the trigger was created (`before`, `inherited_bindings`).
pub(in crate::oracle::canonical) fn extend_delayed_step_trigger(
    cursor: &mut OracleTokenCursor<'_>,
    install: &mut Value,
    mut effects: Vec<Value>,
    first_effect: usize,
    before: &[Value],
    inherited_bindings: &BTreeSet<String>,
) -> MachineResult<()> {
    cursor.enter("lower.delayed.outcome");
    cursor.require(
        install["kind"] == "installDelayedStepTrigger" && install.get("condition").is_none(),
        "a delayed step trigger without an intervening `if` whose instruction the outcome observes",
    )?;
    let mut captures = Captures::new(first_effect);
    if let Some(existing) = install["captureReferences"].as_array() {
        for entry in existing {
            let binding = entry["binding"]
                .as_str()
                .ok_or_else(|| cursor.fail("a named capture of the delayed trigger"))?;
            captures
                .references
                .push((entry["reference"].clone(), binding.to_owned()));
        }
    }
    let own_targets = BTreeSet::new();
    effects.iter_mut().for_each(|effect| {
        capture_references(
            effect,
            None,
            None,
            EventScope::Step,
            &own_targets,
            &mut captures,
        )
    });
    cursor.require(
        captures.untransported.is_none(),
        "delayed outcome actions reading only results bound earlier, single objects and players the trigger captures",
    )?;
    let inside = binding_use(&effects);
    let captured_names = captures.names();
    let mut earlier = binding_use(before);
    if before.iter().any(super::creates_tokens) {
        earlier.produced.insert(CREATED_TOKENS_BINDING.to_owned());
    }
    let captured = inside
        .read
        .difference(&inside.produced)
        .filter(|binding| !captured_names.contains(*binding))
        .cloned()
        .collect::<Vec<_>>();
    cursor.require(
        captured.iter().all(|binding| {
            earlier.produced.contains(binding) || inherited_bindings.contains(binding)
        }) && inside
            .decisions_read
            .iter()
            .all(|decision| inside.produced.contains(decision)),
        "delayed outcome actions whose bound operands are produced before the trigger",
    )?;
    install["effects"] = Value::Array(effects);
    if let Some(fields) = install.as_object_mut() {
        fields.remove("captureBindings");
        fields.remove("captureReferences");
    }
    if !captured.is_empty() {
        install["captureBindings"] = json!(captured);
    }
    if !captures.references.is_empty() {
        install["captureReferences"] = captures.lowered();
    }
    Ok(())
}

/// The end of a created trigger's range over its own sentence and the
/// immediately following actions of the program that read a result its
/// actions produce (`When that creature dies this turn, exile ... cards ...,
/// then choose a card exiled this way. Until the end of your next turn, you
/// may play that card.`). Such an action has no operand until the created
/// trigger resolves, so it is an action of that trigger (CR 603.7, 608.2c),
/// performed with the results its earlier actions bound. A reader that is
/// not contiguous with the range, an action between that reads nothing it
/// produced, or a conditional or iteration frame crossing the readers keeps
/// the range unchanged, and the result-scope check refuses the reader. A
/// replacement, a next-damage shield and a trigger with an intervening `if`
/// (whose condition governs exactly the stated range) are never extended.
fn result_reader_end(
    frame: &DelayedFrameNode,
    conditionals: &[SentenceConditionalNode],
    iterations: &[IterationFrameNode],
    action_starts: &[(usize, usize)],
    effects: &[Value],
) -> usize {
    if frame.intervening.is_some()
        || matches!(
            frame.rule,
            EffectCreatedRuleNode::Replacement(_) | EffectCreatedRuleNode::NextDamage(_)
        )
    {
        return frame.end_effect;
    }
    // `action_starts` has one entry per action position and a final end.
    let Some(positions) = action_starts.len().checked_sub(1) else {
        return frame.end_effect;
    };
    let range = |position: usize| action_starts[position].0..action_starts[position + 1].0;
    let crosses_frame = |position: usize| {
        conditionals
            .iter()
            .any(|conditional| conditional.start() <= position && position < conditional.end())
            || iterations.iter().any(|iteration| {
                iteration.first_effect <= position && position < iteration.end_effect
            })
    };
    let own = action_starts[frame.first_effect].0..action_starts[frame.end_effect].0;
    let mut produced = binding_use(&effects[own]).produced;
    let mut end = frame.end_effect;
    let mut position = frame.end_effect;
    while position < positions && !crosses_frame(position) {
        let lowered = &effects[range(position)];
        // A position an earlier fold emptied (the inner actions of a created
        // rule already moved into its install) belongs to that rule's run.
        if lowered.is_empty() {
            position += 1;
            continue;
        }
        let uses = binding_use(lowered);
        if !uses
            .read
            .iter()
            .chain(uses.decisions_read.iter())
            .any(|binding| produced.contains(binding))
        {
            break;
        }
        produced.extend(uses.produced);
        position += 1;
        end = position;
    }
    end
}

/// The intervening `if` of a delayed step trigger (CR 603.4): the
/// conditional instruction the parser read right after the preposed timing.
/// It governs exactly the frame's actions and has no other branch; its
/// lowered condition moves onto the trigger, which checks it when it
/// triggers and as it resolves, so the conditional instruction itself is no
/// longer wrapped around the frame.
fn intervening_condition(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &DelayedFrameNode,
    conditionals: &[SentenceConditionalNode],
    conditions: &mut [Option<Value>],
) -> Result<Option<Value>, EffectSequenceLoweringFailure> {
    let Some(index) = frame.intervening else {
        return Ok(None);
    };
    cursor.enter("lower.delayed.intervening-if");
    cursor.require(
        matches!(frame.rule, EffectCreatedRuleNode::Step(_)),
        "an intervening `if` on a delayed step trigger",
    )?;
    let governs_frame = conditionals.get(index).is_some_and(|conditional| {
        conditional.then_first == frame.first_effect
            && conditional.then_end == frame.end_effect
            && conditional.else_end.is_none()
    });
    cursor.require(
        governs_frame,
        "an intervening `if` governing exactly the delayed actions, without `Otherwise` or `instead`",
    )?;
    let condition = conditions.get_mut(index).and_then(Option::take);
    cursor.require(
        condition.is_some(),
        "an intervening `if` lowered at the first delayed action",
    )?;
    Ok(condition)
}

fn reads_event_damage(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(reads_event_damage),
        Value::Object(object) => {
            object.get("kind").and_then(Value::as_str) == Some("eventDamage")
                || object.values().any(reads_event_damage)
        }
        _ => false,
    }
}

/// `The next time SOURCE of your choice would deal [combat] damage to you
/// this turn, prevent that damage.` (CR 615.7): one prevention shield, used
/// once, whose source the controller chooses on resolution (CR 609.7a).
fn lower_next_damage_shield(
    cursor: &mut OracleTokenCursor<'_>,
    shield: &NextDamageRuleNode,
    governed: &[Value],
) -> Result<Value, EffectSequenceLoweringFailure> {
    require_this_turn(cursor, shield.lifetime)?;
    let event = &shield.event;
    cursor.enter("lower.next-damage.recipient");
    // `would deal damage to you` names the protected player; without a
    // recipient the shield covers the source's next damage to anything.
    let protects_controller =
        event.recipients == [DamageEventRecipient::Player(DamagePlayerRecipient::You)];
    cursor.require(
        protects_controller || event.recipients.is_empty(),
        "you or no recipient for the next damage",
    )?;
    cursor.enter("lower.next-damage.amount-guard");
    cursor.require(
        event.minimum.is_none() && event.maximum.is_none(),
        "a next damage event without an amount guard",
    )?;
    cursor.enter("lower.next-damage.kind");
    let combat_only = match event.kind {
        DamageKind::Any => false,
        DamageKind::Combat => true,
        DamageKind::Noncombat => {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail("any or combat damage for a next-damage shield"),
            ));
        }
    };
    cursor.enter("lower.next-damage.source");
    let source = event
        .source
        .as_ref()
        .ok_or_else(|| cursor.fail("the damage source the shield names"))?;
    let filter = lower_chosen_damage_source_filter(cursor, source)?;
    cursor.enter("lower.next-damage.action");
    cursor.require(
        governed.len() == 1
            && governed[0]["kind"] == "preventDamage"
            && governed[0]["amount"]["kind"] == "eventDamage"
            && governed[0].get("recipient").is_none()
            && governed[0].get("source").is_none()
            && governed[0]["combatOnly"] == json!(false),
        "exactly `prevent that damage` or `that damage is dealt to PARTY instead` as the shield's modification",
    )?;
    let mut shield = json!({
        "kind": "preventDamage",
        "amount": {"kind": "all"},
        "combatOnly": combat_only,
        "sourceChoice": {"where": filter},
        "nextTimeOnly": true,
        "duration": {"kind": "untilEndOfCurrentTurn"},
    });
    if protects_controller {
        shield["recipient"] = controller();
    }
    // CR 614.9: the same once-only shield redirects instead of preventing.
    if let Some(redirect) = governed[0].get("redirectTo") {
        shield["redirectTo"] = redirect.clone();
    }
    Ok(shield)
}

/// One delayed triggered ability over its lowered range (CR 603.7).
fn lower_delayed_trigger(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &DelayedFrameNode,
    target_bindings: &[(TargetBinding, String)],
    inherited_bindings: &BTreeSet<String>,
    own_declarations: &[Value],
    mut intervening: Option<Value>,
    delayed: &mut Vec<Value>,
    before: &[Value],
    after: &[Value],
) -> Result<Value, EffectSequenceLoweringFailure> {
    let scope = match &frame.rule {
        EffectCreatedRuleNode::Trigger(trigger) => match &trigger.event {
            DelayedTriggerEventNode::BoundObjectDeparture { .. } => EventScope::Departure,
            DelayedTriggerEventNode::NextSpellCast { .. } => EventScope::SpellCast,
            DelayedTriggerEventNode::Event { .. }
            | DelayedTriggerEventNode::FollowedObjectEvent { .. }
            | DelayedTriggerEventNode::ControlLoss { .. } => EventScope::Occurrence,
        },
        EffectCreatedRuleNode::Step(_)
        | EffectCreatedRuleNode::Replacement(_)
        | EffectCreatedRuleNode::NextDamage(_) => EventScope::Step,
    };
    // The followed object, read in the trigger's actions, is the object its
    // own departure record binds (CR 603.7c, 603.10a).
    let followed = match &frame.rule {
        EffectCreatedRuleNode::Trigger(EmbeddedDelayedTriggerNode {
            event: DelayedTriggerEventNode::BoundObjectDeparture { object, .. },
            ..
        }) => {
            let followed = followed_object(cursor, *object, target_bindings)?;
            // A card action on the followed object (`return that card to its
            // owner's hand`) acts on the card it became in its public zone,
            // which the departure record finds (CR 400.7, 603.10a).
            let departed_card = json!({"kind": "referencedObject", "object": followed.clone()});
            let event_card = json!({"kind": "triggeringCard"});
            delayed
                .iter_mut()
                .for_each(|effect| replace_reference(effect, &departed_card, &event_card));
            let event_object = json!({"kind": "triggeringPermanent"});
            delayed
                .iter_mut()
                .for_each(|effect| replace_reference(effect, &followed, &event_object));
            // The departed object is a new object in its new zone (CR
            // 400.7): the trigger's actions read only its last known
            // controller or owner, never act on it as a permanent.
            cursor.enter("lower.delayed-trigger.departed-object");
            cursor.require(
                !delayed
                    .iter()
                    .any(|effect| operates_on_event_object(effect, None)),
                "the departed object read only for its last known controller or owner",
            )?;
            Some(followed)
        }
        _ => None,
    };
    // A target an action of the created trigger declares is chosen when that
    // trigger is put on the stack (CR 603.3d), not by the ability that
    // created it: the trigger owns the declarations of its range. Only an
    // occurrence trigger has a moment the shared declaration describes; a
    // step trigger keeps the creating ability's declaration.
    // A range declaring no target leaves every declaration of its actions
    // (a mana `X`) with the creating ability, as before.
    let own_declarations = if scope == EventScope::Occurrence
        && own_declarations
            .iter()
            .any(|decision| decision["kind"] == "chooseTargets")
    {
        own_declarations
    } else {
        &[][..]
    };
    let own_targets = if scope == EventScope::Occurrence {
        cursor.enter("lower.created-trigger.own-targets");
        cursor.require(
            own_declarations
                .iter()
                .all(|decision| decision["kind"] == "chooseTargets" && decision["id"].is_string()),
            "created trigger actions declaring only targets of their own",
        )?;
        let own_targets = own_declarations
            .iter()
            .filter_map(|decision| decision["id"].as_str())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        let declared = target_bindings
            .iter()
            .filter(|(binding, _)| binding.effect_index < frame.first_effect)
            .map(|(_, id)| id.as_str())
            .chain(own_targets.iter().map(String::as_str))
            .collect::<BTreeSet<_>>();
        cursor.require(
            delayed
                .iter()
                .all(|effect| targets_declared_before(effect, &declared)),
            "created trigger actions reading only targets the creating ability or the trigger itself declared",
        )?;
        // The trigger's targets exist only on its own stack object.
        cursor.require(
            !after
                .iter()
                .chain(before)
                .any(|effect| mentions_own_target(effect, &own_targets)),
            "no immediate action reading a target the created trigger declares",
        )?;
        own_targets
    } else {
        BTreeSet::new()
    };
    // A relation anchored on a declared target (`for each creature blocking
    // it`) names its slot symbolically until the program resolves it. The
    // created rule reads that object when it fires, so it must capture it
    // like any other read (CR 603.7c): the range's anchors are resolved
    // against the declarations before the capture.
    super::resolve_relation_target_anchors(cursor, delayed, target_bindings)
        .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?;
    if let Some(condition) = intervening.as_mut() {
        super::resolve_relation_target_anchors(
            cursor,
            std::slice::from_mut(condition),
            target_bindings,
        )
        .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?;
    }
    cursor.enter("lower.delayed.object-references");
    let mut captures = Captures::new(frame.first_effect);
    delayed.iter_mut().for_each(|effect| {
        capture_references(effect, None, None, scope, &own_targets, &mut captures)
    });
    // The intervening `if` reads the same captured objects and earlier
    // results as the actions it guards.
    if let Some(condition) = intervening.as_mut() {
        capture_references(condition, None, None, scope, &own_targets, &mut captures);
    }
    if captures.untransported.is_some() {
        return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(
            "delayed actions reading only results bound earlier, single objects and players the trigger captures, or its own event",
        )));
    }
    let inside = binding_use(
        &delayed
            .iter()
            .chain(intervening.iter())
            .cloned()
            .collect::<Vec<_>>(),
    );
    let captured_names = captures.names();
    let mut earlier = binding_use(before);
    // An earlier creation whose tokens only a later reader names is bound
    // once the whole program is lowered (`bind_created_token_readers`, CR
    // 608.2c): it produces the created tokens the delayed actions capture.
    if before.iter().any(super::creates_tokens) {
        earlier.produced.insert(CREATED_TOKENS_BINDING.to_owned());
    }
    let captured = inside
        .read
        .difference(&inside.produced)
        .filter(|binding| !captured_names.contains(*binding))
        .cloned()
        .collect::<Vec<_>>();
    cursor.require(
        captured.iter().all(|binding| {
            earlier.produced.contains(binding) || inherited_bindings.contains(binding)
        }) && inside.decisions_read.iter().all(|decision| {
            inside.produced.contains(decision)
                || scope.own_event_decision(decision)
                || (decision == ANNOUNCED_X_DECISION && fixes_announced_x(&frame.rule))
        }),
        "delayed actions whose bound operands are produced earlier in the same program",
    )?;
    cursor.enter("lower.delayed.result-scope");
    let later = binding_use(after);
    cursor.require(
        later
            .read
            .iter()
            .chain(later.decisions_read.iter())
            .all(|binding| !inside.produced.contains(binding)),
        "no later immediate action reading a result of the delayed actions",
    )?;
    let mut install = match &frame.rule {
        EffectCreatedRuleNode::Step(timing) => {
            let mut install = json!({
                "kind": "installDelayedStepTrigger",
                "step": timing.step.runtime_step(),
                "controller": controller(),
                "effects": delayed.clone(),
            });
            if !captured.is_empty() {
                install["captureBindings"] = json!(captured);
            }
            if let Some(condition) = intervening.take() {
                install["condition"] = condition;
            }
            match timing.turn {
                DelayedStepTurnNode::AnyTurn => {}
                DelayedStepTurnNode::ControllerTurn => install["turnOf"] = controller(),
                DelayedStepTurnNode::NextTurn => install["nextTurn"] = json!(true),
                // Expires with this turn when no such step comes.
                DelayedStepTurnNode::ThisTurn => install["thisTurnOnly"] = json!(true),
                DelayedStepTurnNode::ControllerThisTurn => {
                    install["turnOf"] = controller();
                    install["thisTurnOnly"] = json!(true);
                }
                // The controller's next turn: neither a step of this turn
                // nor one of another player's turn.
                DelayedStepTurnNode::ControllerNextTurn => {
                    install["turnOf"] = controller();
                    install["nextTurn"] = json!(true);
                }
                // `the first upkeep` (CR 500.1): the step of the game's
                // first turn; it never waits for a later one.
                DelayedStepTurnNode::FirstTurnOfGame => install["gameTurnOrdinal"] = json!(1),
                // `your first upkeep`: the step of the controller's first
                // turn of the game.
                DelayedStepTurnNode::ControllerFirstTurnOfGame => {
                    install["turnOf"] = controller();
                    install["gameTurnOrdinal"] = json!(1);
                }
                // `that turn's STEP` (CR 500.7): only that step of the extra
                // turn an earlier action created, bound once the program is
                // lowered (`created_turn.rs`).
                DelayedStepTurnNode::CreatedTurn => {
                    install["duringTurn"] = super::created_turn_reference();
                }
            }
            install
        }
        EffectCreatedRuleNode::Trigger(trigger) => {
            cursor.enter("lower.delayed-trigger.bound-results");
            cursor.require(
                captured.is_empty(),
                "delayed trigger actions reading no result an earlier action bound",
            )?;
            match &trigger.event {
                DelayedTriggerEventNode::Event { event, condition } => {
                    let mut install = lower_created_event_trigger(
                        cursor,
                        trigger,
                        event,
                        condition.as_ref(),
                        None,
                        delayed,
                        own_declarations,
                        &mut captures,
                    )?;
                    if trigger.damaged_this_way {
                        cursor.enter("lower.created-trigger.damaged-objects");
                        cursor.require(
                            before
                                .iter()
                                .any(|effect| effect["kind"].as_str() == Some("dealDamage")),
                            "an earlier damage action whose damaged objects `dealt damage this way` names",
                        )?;
                        install["eventObjects"] = json!({ "kind": "damagedThisResolution" });
                    }
                    return Ok(install);
                }
                // The created trigger observes the followed object, captured
                // with its identity like any other captured object (CR
                // 603.7c, 400.7).
                DelayedTriggerEventNode::FollowedObjectEvent {
                    object,
                    event,
                    condition,
                } => {
                    let followed = followed_object(cursor, *object, target_bindings)?;
                    return lower_created_event_trigger(
                        cursor,
                        trigger,
                        event,
                        condition.as_ref(),
                        Some(followed),
                        delayed,
                        own_declarations,
                        &mut captures,
                    );
                }
                // The controller's loss of control of the followed object
                // (CR 108.4): the runtime observes it with that object in
                // the source role, like any followed-object event.
                DelayedTriggerEventNode::ControlLoss { object } => {
                    let followed = followed_object(cursor, *object, target_bindings)?;
                    return install_created_trigger(
                        cursor,
                        trigger,
                        json!({"kind": "controlLost", "object": {"kind": "self"}}),
                        None,
                        Some(followed),
                        delayed,
                        own_declarations,
                        &mut captures,
                    );
                }
                _ => {}
            }
            match &trigger.event {
                DelayedTriggerEventNode::BoundObjectDeparture { departure, .. } => {
                    let mut install = json!({
                        "kind": "installDelayedZoneChangeTrigger",
                        "controller": controller(),
                        "trackedObject": followed
                            .clone()
                            .expect("a departure trigger follows its object"),
                        "effects": delayed.clone(),
                    });
                    // Without a stated duration the trigger waits for the
                    // object's one departure (CR 603.7c); the runtime keeps
                    // it while the object is the same object.
                    cursor.enter("lower.created-rule.lifetime");
                    match trigger.lifetime {
                        CreatedRuleLifetime::ThisTurn => {
                            install["duration"] = json!({"kind": "untilEndOfCurrentTurn"})
                        }
                        CreatedRuleLifetime::Unstated => {}
                        _ => {
                            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                                cursor.fail(
                                    "a departure trigger lasting this turn or without a stated duration",
                                ),
                            ));
                        }
                    }
                    match departure {
                        ObjectDeparture::Dies => install["destinations"] = json!(["graveyard"]),
                        ObjectDeparture::LeavesBattlefield => {
                            install["anyDestination"] = json!(true)
                        }
                    }
                    install
                }
                DelayedTriggerEventNode::NextSpellCast { predicate } => {
                    require_this_turn(cursor, trigger.lifetime)?;
                    cursor.enter("lower.delayed-trigger.spell-cast.captures");
                    cursor.require(
                        captures.references.is_empty(),
                        "a next-spell trigger reading only its own cast record",
                    )?;
                    json!({
                        "kind": "installDelayedSpellCastTrigger",
                        "player": controller(),
                        "where": lower_spell_object_predicate(predicate).unwrap_or(Value::Null),
                        "duration": {"kind": "untilEndOfCurrentTurn"},
                        "effects": delayed.clone(),
                    })
                }
                DelayedTriggerEventNode::Event { .. }
                | DelayedTriggerEventNode::FollowedObjectEvent { .. }
                | DelayedTriggerEventNode::ControlLoss { .. } => {
                    unreachable!("an occurrence trigger is lowered by its own function")
                }
            }
        }
        EffectCreatedRuleNode::Replacement(_) | EffectCreatedRuleNode::NextDamage(_) => {
            unreachable!("a created replacement is lowered without a delayed trigger")
        }
    };
    if !captures.references.is_empty() {
        install["captureReferences"] = captures.lowered();
    }
    Ok(install)
}

/// The lifetime of every created rule other than an occurrence trigger.
fn require_this_turn(
    cursor: &mut OracleTokenCursor<'_>,
    lifetime: CreatedRuleLifetime,
) -> Result<(), EffectSequenceLoweringFailure> {
    cursor.enter("lower.created-rule.lifetime");
    cursor.require(
        lifetime == CreatedRuleLifetime::ThisTurn,
        "a created rule that lasts this turn",
    )?;
    Ok(())
}

/// `When|Whenever EVENT this turn, ACTIONS.` (CR 603.7): a created triggered
/// ability whose event is the shared event pattern of a printed trigger,
/// lowered by the same event lowering. `when` is consumed by its first
/// occurrence (CR 603.7c); `whenever` lasts for its lifetime.
///
/// A trigger over a followed object reads its event with the source in the
/// subject role; `followedObject` names the capture the runtime observes in
/// that role instead, and the trigger ends when that object stops being the
/// same object (CR 400.7).
#[allow(clippy::too_many_arguments)]
fn lower_created_event_trigger(
    cursor: &mut OracleTokenCursor<'_>,
    trigger: &EmbeddedDelayedTriggerNode,
    event: &GenericTriggerEventNode,
    condition: Option<&EventTimeConditionNode>,
    followed: Option<Value>,
    delayed: &[Value],
    own_declarations: &[Value],
    captures: &mut Captures,
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.created-trigger.event");
    let lowered_event = lower_generic_trigger_event(cursor, event)?;
    let event_condition = match condition {
        Some(condition) => Some(lower_event_time_condition(cursor, condition)?),
        None => None,
    };
    install_created_trigger(
        cursor,
        trigger,
        lowered_event,
        event_condition,
        followed,
        delayed,
        own_declarations,
        captures,
    )
}

/// Whether a created trigger's event occurs at most once for each member
/// of its distributive caster (`each opponent casts their first spell of
/// the game`).
fn once_per_caster_event(trigger: &EmbeddedDelayedTriggerNode) -> bool {
    matches!(
        &trigger.event,
        DelayedTriggerEventNode::Event {
            event: GenericTriggerEventNode::SpellCast(cast),
            ..
        } if cast
            .ordinal
            .as_ref()
            .is_some_and(SpellCastEventOrdinal::once_per_caster)
    )
}

/// The `installCreatedTrigger` of one lowered event: its lifetime, its
/// event-time condition, its own declarations, its followed object and its
/// captures (CR 603.7).
#[allow(clippy::too_many_arguments)]
fn install_created_trigger(
    cursor: &mut OracleTokenCursor<'_>,
    trigger: &EmbeddedDelayedTriggerNode,
    lowered_event: Value,
    event_condition: Option<Value>,
    followed: Option<Value>,
    delayed: &[Value],
    own_declarations: &[Value],
    captures: &mut Captures,
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.created-rule.lifetime");
    let mut one_shot = !trigger.repeats;
    let duration = match trigger.lifetime {
        // `When each opponent casts their first spell of the game,` (CR
        // 603.7c): the event is written for each member of a distributive
        // caster, whose own ordinal spell of the game is cast at most once.
        // The created trigger observes each member's one occurrence, so it
        // lasts for the game without ever triggering twice for a member.
        CreatedRuleLifetime::Unstated if !trigger.repeats && once_per_caster_event(trigger) => {
            one_shot = false;
            json!({"kind": "restOfGame"})
        }
        CreatedRuleLifetime::ThisTurn => json!({"kind": "untilEndOfCurrentTurn"}),
        CreatedRuleLifetime::UntilYourNextTurn => {
            json!({"kind": "untilNextTurn", "player": controller()})
        }
        CreatedRuleLifetime::UntilYourNextUpkeep => {
            json!({"kind": "untilNextUpkeep", "player": controller()})
        }
        // The runtime decides whether a created trigger may last that long.
        CreatedRuleLifetime::RestOfGame => json!({"kind": "restOfGame"}),
        // No stated duration (CR 603.7c): a trigger over a followed object
        // lasts while that object is the same object; any other `when`
        // trigger lasts until it triggers once.
        CreatedRuleLifetime::Unstated if followed.is_some() => {
            json!({"kind": "whileFollowedObject"})
        }
        CreatedRuleLifetime::Unstated if !trigger.repeats => json!({"kind": "untilTriggered"}),
        CreatedRuleLifetime::Unstated => {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail(
                    "a stated duration for a repeating created trigger that follows no object",
                ),
            ));
        }
    };
    let followed_binding = followed.map(|followed| captures.binding_for(followed));
    let mut install = json!({
        "kind": "installCreatedTrigger",
        "controller": controller(),
        "event": lowered_event,
        "oneShot": one_shot,
        "duration": duration,
        "effects": delayed,
    });
    if let Some(condition) = event_condition {
        install["eventCondition"] = condition;
    }
    if !own_declarations.is_empty() {
        install["declaration"] =
            json!({"kind": "castingDeclaration", "decisions": own_declarations});
    }
    if let Some(binding) = followed_binding {
        install["followedObject"] = json!(binding);
    }
    if !captures.references.is_empty() {
        install["captureReferences"] = captures.lowered();
    }
    Ok(install)
}
