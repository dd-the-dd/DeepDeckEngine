use super::super::*;
use crate::oracle::{
    CommandZoneFace, characteristic_vocabulary::type_line_has_permanent_card_type,
    command_zone_face, syntax::AbilityInput,
};

/// Outcomes preserve ownership from the typed event envelope. Cursor
/// advancement and diagnostic labels never decide semantic commitment.
pub(in crate::oracle::canonical) enum GenericTriggerProgramAttempt {
    NotApplicable,
    RejectedCandidate(MachineFailure),
    FailedCommitted(MachineFailure),
    Parsed(CanonicalRuleDraft),
}

/// The common parent never reparses source text. Once the event is a complete
/// typed envelope, this parent owns its guard/program and any failure there.
pub(in crate::oracle::canonical) fn try_parse_generic_trigger_program(
    input: &AbilityInput<'_>,
) -> GenericTriggerProgramAttempt {
    let mut cursor = OracleTokenCursor::new("generic-trigger-program", input.tokens);
    // The ability's resolved source names are readable everywhere in the
    // ability, its event and intervening condition included (`if it has
    // greater power than NAME`), not only inside the effect sequence.
    cursor.replace_source_names(Some(input.name_links.into()));
    let envelope = match try_recognize_generic_trigger_envelope(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    ) {
        GenericTriggerEnvelopeAttempt::NotClaimed => {
            return GenericTriggerProgramAttempt::NotApplicable;
        }
        GenericTriggerEnvelopeAttempt::RejectedCandidate(failure) => {
            return GenericTriggerProgramAttempt::RejectedCandidate(failure);
        }
        GenericTriggerEnvelopeAttempt::FailedCommitted(failure) => {
            return GenericTriggerProgramAttempt::FailedCommitted(failure);
        }
        GenericTriggerEnvelopeAttempt::Recognized(envelope) => envelope,
    };
    match compile_recognized_trigger_program(input, &mut cursor, envelope) {
        Ok(draft) => GenericTriggerProgramAttempt::Parsed(draft),
        Err(failure) => GenericTriggerProgramAttempt::FailedCommitted(failure),
    }
}

fn compile_recognized_trigger_program(
    input: &AbilityInput<'_>,
    cursor: &mut OracleTokenCursor<'_>,
    envelope: GenericTriggerEnvelopeNode,
) -> MachineResult<CanonicalRuleDraft> {
    // The zone the ability functions from (CR 113.6) follows from the typed
    // event: the spell's own cast functions on the stack for any spell, a
    // battlefield observer needs a permanent face. A card zone the guard or
    // the program declares replaces the battlefield; the face is checked
    // once that zone is known.
    cursor.enter("trigger.program.permanent-face");
    let face_cursor = cursor.clone();
    let battlefield_face = !envelope.event.requires_permanent_face()
        || envelope.event.functions_on_the_stack()
        || type_line_has_permanent_card_type(input.face_type_line);
    // A plane, phenomenon or scheme functions from the command zone (CR
    // 311.4, 312.4, 314.4); its command-zone events are observed only there.
    let command_face = command_zone_face(input.face_type_line);
    command_zone_events_fit_face(&face_cursor, &envelope.event, command_face)?;
    // CR 701.28: `transforms into FACE` is observed by the abilities of the
    // face the permanent turned to, so FACE must print this ability.
    cursor.enter("trigger.program.transformed-face");
    cursor.require(
        envelope
            .event
            .transformed_into()
            .is_none_or(|face| face.eq_ignore_ascii_case(input.face_name)),
        "`transforms into` naming the face that prints this ability",
    )?;
    let event = lower_generic_trigger_event(cursor, &envelope.event)?;
    // `while CONDITION` / an unmatched turn owner: checked as the event
    // occurs (CR 603.2), never on resolution like the intervening `if`. The
    // occurrence ordinal (`for the first time each turn`) goes on the event.
    let (event, event_condition) = match envelope.event_condition.as_ref() {
        Some(condition) => lower_event_time_modifiers(cursor, event, condition)?,
        None => (event, None),
    };
    let mut construction = vec![(
        "Resolve the event envelope; leave the guard and body pending".into(),
        json!({"syntax":"triggeredProgram", "event":event,
            "eventTokens":[0,envelope.body_start], "pendingFromToken":envelope.body_start}),
    )];
    let node = recognize_trigger_program_tail(
        cursor,
        SyntaxNode {
            tokens: 0..envelope.body_start,
            value: envelope.event,
        },
        input.name_links,
        input.name_resolution_failure,
        source_attachment_role(input.face_type_line),
    )?;
    // `if you control another Human` / `two or more other creatures` (CR
    // 603.4): `other` excludes the object the ability is about. When that
    // object is the ability's source (its own entry, its own attack, or an
    // event that binds no object), the count excludes the source's current
    // battlefield incarnation, which the runtime authenticates by instance
    // and zone identity both when the trigger is put on the stack and when
    // it resolves; once the source left the battlefield nothing is excluded
    // (CR 400.7). An event that binds another object (`Whenever a Mountain
    // you control enters, if you control at least five other Mountains`)
    // makes `other` exclude that object instead: the count excludes the
    // triggering event's object while it is the incarnation the event saw.
    let other_names_event_object = node
        .guard
        .as_ref()
        .is_some_and(|guard| guard_excludes_source(&guard.value))
        && guard_other_names_event_object(&node.event.value);
    let condition = node
        .guard
        .as_ref()
        .map(|guard| {
            lower_sentence_condition(
                cursor,
                &guard.value,
                &ConditionObjectBindings {
                    permanent_targets: &[],
                    card_targets: &[],
                    card_focus: None,
                    previous_action_result: None,
                },
            )
        })
        .transpose()?;
    let condition = match condition {
        Some(mut condition) if other_names_event_object => {
            cursor.enter("trigger.program.guard-other-event-object");
            cursor.require(
                exclude_event_object_instead_of_source(&mut condition),
                "an exclusion of the triggering event's object for `other` on a permanent count",
            )?;
            Some(condition)
        }
        condition => condition,
    };
    construction.push((
        "Compose the typed condition and effect sequence within their token ranges".into(),
        json!({"syntax":"triggeredProgram", "event":event,
            "eventTokens":[node.event.tokens.start,node.event.tokens.end],
            "condition":condition,
            "conditionTokens":node.guard.as_ref().map(|n| vec![n.tokens.start,n.tokens.end]),
            "programTokens":[node.program.tokens.start,node.program.tokens.end],
            "actionCount":node.program.value.action_count()}),
    ));
    // The lowering reads the frame's event card through the same environment.
    let enclosing =
        cursor.replace_binding_environment(Some(std::sync::Arc::new(BindingEnvironment {
            frame: FrameBindings {
                event_card: event_card_zone(&node.event.value),
                ..FrameBindings::default()
            },
            ..BindingEnvironment::default()
        })));
    let lowered = match &node.program.value {
        // X is lowered provisionally; the card-composition validator accepts
        // it only with a typed producer of this rule (CR 107.3m).
        TriggerBodyNode::Program(program) => lower_effect_program_with_context(
            cursor,
            program,
            EffectSequenceLoweringContext::ValidateXAfterCardComposition,
        ),
        TriggerBodyNode::Modal(modal) => lower_effect_sequence_modal(cursor, modal),
    };
    cursor.replace_binding_environment(enclosing);
    let mut lowered = lowered?;
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one executable action",
    )?;
    if event["kind"] == "attachedPermanentManaAbilityActivated" {
        normalize_attached_mana_performers(&mut lowered.effects);
    }
    // CR 605.1b: a trigger on an enchanted permanent's mana ability whose
    // program adds mana is a triggered mana ability. It resolves at once as
    // part of that mana ability (CR 605.4a) when every action adds mana to
    // the enchanted permanent's controller and nothing is declared; any
    // other mana-adding program has no typed runtime context. A program
    // that adds no mana is an ordinary triggered ability.
    if event["kind"] == "attachedPermanentManaAbilityActivated"
        && lowered.effects.iter().any(adds_mana)
        && !(condition.is_none()
            && event_condition.is_none()
            && node.limit.is_none()
            && lowered.decisions.is_empty()
            && attached_mana_trigger_is_folded(&lowered.effects))
    {
        cursor.enter("trigger.program.attached-mana-ability");
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::EventMatcher,
            "a checked mana discovery for a triggered mana ability of the enchanted permanent",
        ));
    }
    // `set that scheme in motion again` (CR 701.32b): `that scheme` is the
    // scheme the triggering `set a scheme in motion` event binds.
    if lowered.effects.iter().any(names_triggering_scheme) {
        cursor.enter("trigger.program.triggering-scheme");
        cursor.require(
            event_binds_scheme(&event),
            "a `you set a scheme in motion` event binding `that scheme` (CR 701.32b)",
        )?;
    }
    let trigger_zone = declared_trigger_zone(
        cursor,
        node.guard.as_ref().map(|guard| &guard.value),
        envelope.event_condition.as_ref(),
        &lowered.effects,
        &node.event.value,
    )?;
    // `return this card to your hand` presupposes the card is in its
    // owner's graveyard (CR 113.6k). Only the intervening `if` stating that
    // zone or an event putting the source itself into a graveyard proves
    // it; any other trigger (`At the beginning of your upkeep`, `When this
    // creature enters`) would move a card from a zone it is not in.
    if lowered
        .effects
        .iter()
        .any(super::holds_presupposed_source_origin)
    {
        cursor.enter("trigger.program.source-zone-unproved");
        cursor.require(
            trigger_zone == TriggerZone::Graveyard || event_puts_source_into_graveyard(&event),
            "an intervening `if this card is in your graveyard` or an event putting this card into a graveyard, for a source moved from an unwritten zone",
        )?;
        lowered
            .effects
            .iter_mut()
            .for_each(super::strip_presupposed_source_origin);
    }
    let trigger_zone = match command_face {
        Some(_) => {
            // The command-zone card's zone of function replaces the
            // battlefield; a card zone stated by the guard or the program is
            // another zone this card never functions from.
            cursor.enter("trigger.program.zone-of-function.command");
            cursor.require(
                trigger_zone == TriggerZone::Battlefield,
                "no other zone of function for an ability of a plane, phenomenon or scheme (CR 311.4, 314.4)",
            )?;
            TriggerZone::Command
        }
        None => trigger_zone,
    };
    if matches!(
        trigger_zone,
        TriggerZone::Battlefield
            | TriggerZone::CommandZoneOrBattlefield
            | TriggerZone::GraveyardOrBattlefield
    ) && !battlefield_face
    {
        return Err(
            face_cursor.fail("a permanent source face for this battlefield triggered ability")
        );
    }
    cursor.enter("trigger.program.zone-of-function.event");
    if !trigger_zone.observes(&event) {
        return Err(cursor.engine_gap(
            crate::oracle::canonical::engine_gap::EngineGap::EventMatcher,
            "a runtime observer of this event for a source in its zone of function (CR 113.6)",
        ));
    }
    let mut rule = json!({"kind":"triggeredAbility", "source":self_ref(), "event":event, "effects":lowered.effects});
    if let Some(zone) = trigger_zone.card_zone_name() {
        rule["triggerZone"] = json!(zone);
    }
    if let Some(condition) = condition {
        rule["condition"] = condition;
    }
    if let Some(event_condition) = event_condition {
        rule["eventCondition"] = event_condition;
    }
    if !lowered.decisions.is_empty() {
        rule["declaration"] = json!({"kind":"castingDeclaration", "decisions":lowered.decisions});
    }
    // Unique per ability on this face: the runtime counts per source and id,
    // within the turn or over the game object's lifetime (CR 400.7).
    match node.limit {
        Some(TriggerLimitNode::EachTurn(count)) if count > 1 => {
            rule["triggerLimit"] = json!({
                "kind": "timesEachTurn",
                "count": count,
                "id": format!("timesEachTurn:{}", input.source.line_start),
            });
        }
        Some(TriggerLimitNode::EachTurn(_)) => {
            rule["triggerLimit"] = json!({
                "kind": "onceEachTurn",
                "id": format!("onceEachTurn:{}", input.source.line_start),
            });
        }
        Some(TriggerLimitNode::OncePerGameObject) => {
            rule["triggerLimit"] = json!({
                "kind": "oncePerGameObject",
                "id": format!("oncePerGameObject:{}", input.source.line_start),
            });
        }
        None => {}
    }
    construction.push((
        "Lower the composed syntax into canonical primitive IR".into(),
        rule.clone(),
    ));
    let mut result = draft(
        rule,
        &["Compose the shared event, Boolean guard and action program"],
    );
    result.construction = construction;
    Ok(result)
}

/// The zone a triggered ability functions from (CR 113.6), one typed
/// attribute of the trigger frame. The battlefield is the default; the
/// stack is the zone of a spell's own cast observer (CR 601.2i); a card zone
/// is declared by the ability's own evidence (an intervening `if this card
/// is in your graveyard`, or a program that moves `this card` out of that
/// zone), never by the card's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TriggerZone {
    Battlefield,
    Stack,
    Graveyard,
    Hand,
    Exile,
    /// A face-up plane, phenomenon or scheme (CR 311.4, 312.4, 314.4).
    Command,
    /// A commander's own `if NAME is in the command zone [or on the
    /// battlefield]` (CR 113.6, 903.3d), declared by the guard atom.
    CommandZoneOrBattlefield,
    /// A card's own `if NAME is in your graveyard or on the battlefield`
    /// (CR 113.6), declared by the guard atom.
    GraveyardOrBattlefield,
}

/// Lowered event kinds a card-zone observer (a card in a graveyard, a
/// face-up command-zone card, CR 113.6) observes through the shared
/// publication of their family: the runtime publication routines read the
/// card-zone trigger sources with the matcher of their battlefield observers
/// (`engine::zone_of_function::CARD_ZONE_OBSERVED_EVENT_KINDS`, mirrored
/// here). Kinds whose shape relates the observer to a moved, damaged or
/// attacking object are admitted by [`card_zone_observes`] instead.
const CARD_ZONE_OBSERVED_EVENT_KINDS: [&str; 25] = [
    "permanentEntered",
    "stepBegan",
    "cardDrawn",
    "lifeGained",
    "controlledCreaturesAttacked",
    "crimeCommitted",
    "proliferated",
    "dieRolled",
    "coinFlipped",
    "clashed",
    "permanentExerted",
    "cardMilled",
    "cardsMilled",
    "becameMonarch",
    "librarySearched",
    "playerCountersAdded",
    "cardCycled",
    "ringTempted",
    "dungeonCompleted",
    "controlledPermanentManaAbilityActivated",
    "controlledCreaturesCombatDamageToPlayer",
    "combatDamageReceived",
    "countersPlaced",
    "roomFullyUnlocked",
    "nonManaAbilityActivated",
];

/// The event kinds a card-zone observer admits by kind alone (see
/// [`CARD_ZONE_OBSERVED_EVENT_KINDS`]), for the parser/runtime contract test.
pub(in crate::oracle::canonical) fn trigger_card_zone_event_kinds() -> &'static [&'static str] {
    &CARD_ZONE_OBSERVED_EVENT_KINDS
}

/// Whether a reference names the observer itself or the permanent it is
/// attached to: an identity a card outside the battlefield does not have.
fn names_observer_permanent(reference: &Value) -> bool {
    matches!(
        reference["kind"].as_str(),
        Some("self" | "abilitySource" | "attachedPermanent")
    )
}

/// Whether a card-zone observer observes one lowered event (every
/// alternative of a list): a kind of [`CARD_ZONE_OBSERVED_EVENT_KINDS`]
/// that does not name the observer as its object; a spell cast by a player
/// (a spell's own cast is observed on the stack); a completed keyword action
/// of a player; the death or the departure of another permanent; a generic
/// move entering the battlefield, leaving it, or putting cards into a
/// graveyard; a dealt-damage record whose source and recipient are not the
/// observer's own permanent; an attack by permanents of a controller
/// relation. The runtime admits the same shapes
/// (`engine::zone_of_function::card_zone_event_observed`).
fn card_zone_observes(event: &Value) -> bool {
    let object = &event["subject"]["object"];
    match event["kind"].as_str() {
        Some("oneOf") => event["events"]
            .as_array()
            .is_some_and(|events| !events.is_empty() && events.iter().all(card_zone_observes)),
        Some("spellCast") => event["sourceIsSelf"].as_bool() != Some(true),
        Some("abilityPerformed") => event.get("object").is_none(),
        Some(
            "permanentDied" | "permanentLeftBattlefield" | "controlledPermanentLeftBattlefield",
        ) => event.get("object").is_none(),
        Some("damageDealtBySource") => {
            !names_observer_permanent(&event["source"])
                && !names_observer_permanent(&event["recipient"])
        }
        Some("eventPattern") => match event["lemma"].as_str() {
            Some("move") => match object["kind"].as_str() {
                Some("cards") => event["to"] == "graveyard",
                Some("permanents") => {
                    event["to"] == "battlefield" || event["from"] == "battlefield"
                }
                _ => false,
            },
            Some("dealDamage") => {
                event
                    .get("source")
                    .is_none_or(|source| !names_observer_permanent(source))
                    && event
                        .get("recipient")
                        .is_none_or(|recipient| !names_observer_permanent(recipient))
            }
            Some("attack") => matches!(
                object["kind"].as_str(),
                Some("permanents" | "controlledPermanent")
            ),
            _ => false,
        },
        Some(kind) => {
            CARD_ZONE_OBSERVED_EVENT_KINDS.contains(&kind)
                && event
                    .get("object")
                    .is_none_or(|object| !names_observer_permanent(object))
        }
        None => false,
    }
}

impl TriggerZone {
    /// The engine name of a card zone outside the battlefield and the
    /// stack, written as the rule's `triggerZone`; `None` for the default
    /// battlefield and for a spell's own cast, typed by its event.
    fn card_zone_name(self) -> Option<&'static str> {
        match self {
            Self::Battlefield | Self::Stack => None,
            Self::Graveyard => Some("graveyard"),
            Self::Hand => Some("hand"),
            Self::Exile => Some("exile"),
            Self::Command => Some("command"),
            Self::CommandZoneOrBattlefield => Some("commandZoneOrBattlefield"),
            Self::GraveyardOrBattlefield => Some("graveyardOrBattlefield"),
        }
    }

    /// Whether the runtime observes this lowered event for a source in this
    /// zone. The battlefield and the stack keep their event lowering; a
    /// graveyard and the command zone share the card-zone publications
    /// ([`card_zone_observes`]), the command zone adding its own variant
    /// events; the hand has no observer of a printed triggered ability (an
    /// explicit engine gap).
    fn observes(self, event: &Value) -> bool {
        match self {
            Self::Battlefield | Self::Stack => true,
            // The battlefield observes every event; the graveyard half
            // admits the card-zone publications only.
            Self::Graveyard | Self::GraveyardOrBattlefield => card_zone_observes(event),
            // Exiled cards (`if this card is suspended`, CR 113.6k) and a
            // commander in the command zone (eminence) observe step
            // beginnings (`enqueue_step_triggers`) and every card-zone
            // publication (`engine::card_zone_observers`).
            // An exiled card also observes the removal of its own counters
            // (`enqueue_counter_removed_triggers`, the suspend publication).
            Self::Exile => step_or_card_zone_observed(event) || source_counter_removal(event),
            Self::CommandZoneOrBattlefield => step_or_card_zone_observed(event),
            Self::Hand => false,
            Self::Command => command_zone_observes(event),
        }
    }
}

/// Whether a lowered event is the removal of the source's own counters
/// (CR 122.1), published for the source in exile as on the battlefield.
fn source_counter_removal(event: &Value) -> bool {
    event["kind"].as_str() == Some("counterRemoved") && event["object"] == self_ref()
}

/// Lowered event kinds published only for face-up command-zone cards by
/// their own publication routine (`engine::command_zone`).
const COMMAND_ZONE_VARIANT_EVENT_KINDS: [&str; 5] = [
    "chaosEnsued",
    "planarDieRolled",
    "planeswalked",
    "phenomenonEncountered",
    "schemeSetInMotion",
];

/// Whether a face-up command-zone card observes one lowered event (every
/// alternative of a list): a variant event, or an event every card-zone
/// observer reads ([`card_zone_observes`]).
fn command_zone_observes(event: &Value) -> bool {
    match event["kind"].as_str() {
        Some("oneOf") => event["events"]
            .as_array()
            .is_some_and(|events| !events.is_empty() && events.iter().all(command_zone_observes)),
        Some(kind) if COMMAND_ZONE_VARIANT_EVENT_KINDS.contains(&kind) => true,
        _ => card_zone_observes(event),
    }
}

/// The command-zone events of a trigger condition list, in written order.
fn command_zone_events(event: &GenericTriggerEventNode, events: &mut Vec<CommandZoneEventNode>) {
    match event {
        GenericTriggerEventNode::Local(LocalTriggerEventNode::CommandZone(event)) => {
            events.push(*event);
        }
        GenericTriggerEventNode::Conditioned { event, .. } => command_zone_events(event, events),
        GenericTriggerEventNode::Compound(members) => {
            for member in members {
                command_zone_events(member, events);
            }
        }
        _ => {}
    }
}

/// A command-zone event is observed only by the face it is about: chaos,
/// the planar die and planeswalking by a plane (CR 311.7, 701.31, 901.9),
/// an encounter by a phenomenon (CR 312.5), a scheme set in motion by a
/// scheme (CR 701.32). On any other face (`When you planeswalk to this
/// plane` printed on a creature) the event has no source to observe it.
fn command_zone_events_fit_face(
    face_cursor: &OracleTokenCursor<'_>,
    event: &GenericTriggerEventNode,
    face: Option<CommandZoneFace>,
) -> MachineResult<()> {
    let mut events = Vec::new();
    command_zone_events(event, &mut events);
    for event in events {
        let fits = match (event, face) {
            (_, None) => false,
            (CommandZoneEventNode::Encountered, Some(face)) => face == CommandZoneFace::Phenomenon,
            (event, Some(face)) if event.is_planar() => face == CommandZoneFace::Plane,
            (event, Some(face)) => event.is_scheme() && face.is_scheme(),
        };
        if !fits {
            let mut cursor = face_cursor.clone();
            cursor.enter("trigger.program.command-zone-face");
            return Err(cursor.fail(match event {
                CommandZoneEventNode::Encountered => {
                    "a phenomenon face for an encounter event (CR 312.5)"
                }
                event if event.is_planar() => {
                    "a plane face for a chaos, planar die or planeswalking event (CR 311.7, 701.31)"
                }
                _ => "a scheme face for a set-in-motion event (CR 701.32)",
            }));
        }
    }
    Ok(())
}

/// The runtime event of one command-zone event. The acting player is the
/// ability's controller (the planar controller, CR 311.5, or the scheme's
/// owner, CR 314.5); the observed card is the ability's own source.
pub(in crate::oracle::canonical) fn lower_command_zone_event(event: CommandZoneEventNode) -> Value {
    match event {
        // Every face-up plane's chaos ability triggers on the one roll (CR
        // 311.7, 901.9b); the event names no card.
        CommandZoneEventNode::ChaosEnsued => json!({"kind": "chaosEnsued"}),
        CommandZoneEventNode::PlanarDieRolled => {
            json!({"kind": "planarDieRolled", "player": controller()})
        }
        CommandZoneEventNode::PlaneswalkedTo => json!({
            "kind": "planeswalked", "direction": "to", "object": self_ref(), "player": controller(),
        }),
        CommandZoneEventNode::PlaneswalkedAwayFrom => json!({
            "kind": "planeswalked", "direction": "awayFrom", "object": self_ref(),
            "player": controller(),
        }),
        CommandZoneEventNode::Encountered => json!({
            "kind": "phenomenonEncountered", "object": self_ref(), "player": controller(),
        }),
        CommandZoneEventNode::SourceSchemeSetInMotion => json!({
            "kind": "schemeSetInMotion", "object": self_ref(), "player": controller(),
        }),
        CommandZoneEventNode::SchemeSetInMotion { ongoing } => {
            let mut lowered = json!({"kind": "schemeSetInMotion", "player": controller()});
            if let Some(ongoing) = ongoing {
                lowered["ongoing"] = json!(ongoing);
            }
            lowered
        }
    }
}

/// Whether a lowered program reads the triggering event's scheme.
fn names_triggering_scheme(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some("triggeringScheme")
                || map.values().any(names_triggering_scheme)
        }
        Value::Array(items) => items.iter().any(names_triggering_scheme),
        _ => false,
    }
}

/// Whether every alternative of a lowered event is a `set a scheme in
/// motion` event about another scheme than the source, which binds the
/// scheme it sets in motion.
fn event_binds_scheme(event: &Value) -> bool {
    match event["kind"].as_str() {
        Some("oneOf") => event["events"]
            .as_array()
            .is_some_and(|events| !events.is_empty() && events.iter().all(event_binds_scheme)),
        Some("schemeSetInMotion") => event.get("object").is_none(),
        _ => false,
    }
}

/// Whether every alternative of an event is a step beginning or a
/// card-zone publication.
fn step_or_card_zone_observed(event: &Value) -> bool {
    match event["kind"].as_str() {
        Some("oneOf") => event["events"].as_array().is_some_and(|events| {
            !events.is_empty() && events.iter().all(step_or_card_zone_observed)
        }),
        _ => step_observed(event) || card_zone_observes(event),
    }
}

/// Whether every alternative of a lowered event is a step beginning.
fn step_observed(event: &Value) -> bool {
    match event["kind"].as_str() {
        Some("oneOf") => event["events"]
            .as_array()
            .is_some_and(|events| !events.is_empty() && events.iter().all(step_observed)),
        Some(kind) => kind == "stepBegan",
        None => false,
    }
}

/// The zone of function a source atom of the guard declares (`if this card
/// is in your graveyard`, `if NAME is in the command zone or on the
/// battlefield`), read through the shared `SourceZoneOfFunction`, or `None`.
fn guard_zone_atom(atom: &ConditionAtom) -> Option<TriggerZone> {
    SourceZoneOfFunction::of_atom(atom).map(|zone| match zone {
        SourceZoneOfFunction::Graveyard => TriggerZone::Graveyard,
        SourceZoneOfFunction::Exile => TriggerZone::Exile,
        SourceZoneOfFunction::Hand => TriggerZone::Hand,
        SourceZoneOfFunction::CommandZoneOrBattlefield => TriggerZone::CommandZoneOrBattlefield,
        SourceZoneOfFunction::GraveyardOrBattlefield => TriggerZone::GraveyardOrBattlefield,
    })
}

/// Whether the event's trigger condition names the ability's own source,
/// which then says where it is (CR 113.6k: `When this creature dies, return
/// this card from your graveyard` functions on the battlefield).
fn event_names_source(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::SourceTransition(_) | GenericTriggerEventNode::SourceEvent(_) => {
            true
        }
        GenericTriggerEventNode::Local(local) => matches!(
            local,
            LocalTriggerEventNode::SourceEntered { .. }
                | LocalTriggerEventNode::SourceAttacked { .. }
                | LocalTriggerEventNode::SourceCycled { .. }
                | LocalTriggerEventNode::LastCounterRemoved { .. }
                | LocalTriggerEventNode::CounterRemoved { .. }
                | LocalTriggerEventNode::SourceDealtDamage { .. }
        ),
        GenericTriggerEventNode::Conditioned { event, .. } => event_names_source(event),
        GenericTriggerEventNode::Compound(members) => members.iter().any(event_names_source),
        _ => false,
    }
}

/// Whether the event reads the object the ability's source is attached to
/// (`enchanted creature`, `equipped creature`, CR 301.5, 303.4).
fn event_reads_source_attachment(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::Local(local) => matches!(
            local,
            LocalTriggerEventNode::AttachedObjectEvent { .. }
                | LocalTriggerEventNode::AttachedObjectBlock { .. }
                | LocalTriggerEventNode::AttachedObjectDeparture { .. }
        ),
        GenericTriggerEventNode::Conditioned { event, .. } => event_reads_source_attachment(event),
        GenericTriggerEventNode::Compound(members) => {
            members.iter().any(event_reads_source_attachment)
        }
        _ => false,
    }
}

/// The card zone a lowered program moves the ability's own source out of
/// (`return this card from your graveyard to your hand`): the `this card`
/// operand of the move is the card in that zone. Moving another card out of
/// a graveyard (`return target creature card from your graveyard`) declares
/// nothing.
fn program_source_origin(value: &Value) -> Option<TriggerZone> {
    match value {
        Value::Object(map) => {
            let moves_source = matches!(
                map.get("kind").and_then(Value::as_str),
                Some("moveCards" | "returnToOwnersHand")
            ) && [map.get("cards"), map.get("object")]
                .into_iter()
                .flatten()
                .any(|moved| *moved == self_ref());
            // A presupposed origin proves no zone of function.
            let presupposed = map
                .get(super::ORIGIN_PRESUPPOSED_FIELD)
                .and_then(Value::as_bool)
                == Some(true);
            // `you may cast this card from your graveyard` (CR 601.2a, 113.6k):
            // the written zone the source is cast from is where the ability
            // functions, so it declares that zone even while presupposed.
            let casts_source = map.get("kind").and_then(Value::as_str) == Some("castAnyNumber")
                && map.get("cards")
                    == Some(&json!({"kind":"referencedObject", "object":self_ref()}));
            let origin = if moves_source && !presupposed {
                match map
                    .get("from")
                    .and_then(|from| from.get("kind"))
                    .and_then(Value::as_str)
                {
                    Some("graveyard") => Some(TriggerZone::Graveyard),
                    Some("hand") => Some(TriggerZone::Hand),
                    _ => None,
                }
            } else if casts_source {
                match map.get("sourceZone").and_then(Value::as_str) {
                    Some("graveyard") => Some(TriggerZone::Graveyard),
                    Some("hand") => Some(TriggerZone::Hand),
                    _ => None,
                }
            } else {
                None
            };
            origin.or_else(|| map.values().find_map(program_source_origin))
        }
        Value::Array(items) => items.iter().find_map(program_source_origin),
        _ => None,
    }
}

/// Whether a lowered event is the ability's own source being put into a
/// graveyard (`When this creature dies`, `is put into a graveyard from
/// anywhere|the battlefield`): it is in that graveyard as the ability
/// resolves unless it left it again (CR 400.7).
fn event_puts_source_into_graveyard(event: &Value) -> bool {
    let source = |object: &Value| *object == self_ref();
    match event["kind"].as_str() {
        Some("permanentDied") => source(&event["object"]),
        Some("permanentLeftBattlefield") => {
            source(&event["object"]) && event["destination"].as_str() == Some("graveyard")
        }
        Some("eventPattern") => {
            event["lemma"].as_str() == Some("move")
                && event["to"].as_str() == Some("graveyard")
                && source(&event["subject"]["object"])
        }
        _ => false,
    }
}

/// The zone of function a triggered ability declares (CR 113.6): a guard
/// conjunct `if this card is in your graveyard` (kept as the intervening
/// `if`, rechecked on resolution, CR 603.4), else a program that moves the
/// ability's own source out of a card zone (CR 113.6k) when the event does
/// not name the source. A source zone atom anywhere else in the guard, or two
/// different zones, fail explicitly.
fn declared_trigger_zone(
    cursor: &mut OracleTokenCursor<'_>,
    guard: Option<&SentenceConditionNode>,
    event_condition: Option<&EventTimeConditionNode>,
    effects: &[Value],
    event: &GenericTriggerEventNode,
) -> MachineResult<TriggerZone> {
    cursor.enter("trigger.program.zone-of-function");
    let conjuncts: Vec<&SentenceConditionNode> = match guard {
        None => Vec::new(),
        Some(BooleanConditionNode::And(operands)) => operands.iter().collect(),
        Some(other) => vec![other],
    };
    let mut zones = conjuncts
        .iter()
        .filter_map(|conjunct| match conjunct {
            BooleanConditionNode::Atom(atom) => guard_zone_atom(atom),
            _ => None,
        })
        .collect::<Vec<_>>();
    // `dies while this card is in your graveyard`: the event's own
    // condition declares the zone the same way (kept as its condition).
    if let Some(EventTimeConditionNode {
        condition: Some(BooleanConditionNode::Atom(atom)),
        ..
    }) = event_condition
        && let Some(zone) = guard_zone_atom(atom)
    {
        zones.push(zone);
    }
    zones.dedup();
    let total = guard.map_or(0, count_guard_zone_atoms);
    cursor.require(
        zones.len() <= 1 && total == conjuncts_with_zone(&conjuncts),
        "one zone of function stated by a conjunct of the intervening `if`",
    )?;
    if let Some(zone) = zones.first() {
        return Ok(*zone);
    }
    if event.functions_on_the_stack() {
        return Ok(TriggerZone::Stack);
    }
    // `When enchanted creature dies, return this card from your graveyard`
    // (CR 603.10a): the event reads what the source is attached to, which
    // only a permanent source has (CR 303.4); the ability looks back to the
    // source on the battlefield, so moving it from the graveyard declares
    // no other zone of function.
    if event_names_source(event) || event_reads_source_attachment(event) {
        return Ok(TriggerZone::Battlefield);
    }
    Ok(effects
        .iter()
        .find_map(program_source_origin)
        .unwrap_or(TriggerZone::Battlefield))
}

/// Every source zone atom of the guard, wherever it is.
fn count_guard_zone_atoms(condition: &SentenceConditionNode) -> usize {
    match condition {
        BooleanConditionNode::Atom(atom) => usize::from(guard_zone_atom(atom).is_some()),
        BooleanConditionNode::And(operands) | BooleanConditionNode::Or(operands) => {
            operands.iter().map(count_guard_zone_atoms).sum()
        }
        BooleanConditionNode::Not(operand) => count_guard_zone_atoms(operand),
    }
}

/// The source zone atoms that are direct conjuncts of the guard.
fn conjuncts_with_zone(conjuncts: &[&SentenceConditionNode]) -> usize {
    conjuncts
        .iter()
        .filter(|conjunct| {
            matches!(conjunct, BooleanConditionNode::Atom(atom) if guard_zone_atom(atom).is_some())
        })
        .count()
}

/// Whether a lowered effect adds mana anywhere in its nested programs.
fn adds_mana(effect: &Value) -> bool {
    match effect {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some("addMana")
                || map.values().any(adds_mana)
        }
        Value::Array(items) => items.iter().any(adds_mana),
        _ => false,
    }
}

fn guard_excludes_source(guard: &SentenceConditionNode) -> bool {
    condition_any(guard, &ConditionAtom::excludes_source)
}

/// Whether the triggering event binds an object other than the ability's
/// source, which an `other` of the guard would then exclude instead of the
/// source (`a Forest you control enters, if you control five other Forests`).
fn guard_other_names_event_object(event: &GenericTriggerEventNode) -> bool {
    if event.observed_object_is_source() {
        return false;
    }
    event.observed_object().is_some()
        || event_frame(event)
            .event_object
            .is_some_and(|slot| !matches!(slot.reference, PermanentEffectReference::Source(_)))
}

/// Rebinds every `other` exclusion of a lowered guard from the ability's
/// source to the triggering event's object. Only a permanent count
/// (`countPermanents`) carries that exclusion; any other exclusion of the
/// source stays unsupported, so the guard is refused rather than reading
/// `other` against the wrong object.
fn exclude_event_object_instead_of_source(condition: &mut Value) -> bool {
    fn rebind(value: &mut Value, rebound: &mut usize, refused: &mut usize) {
        match value {
            Value::Object(fields) => {
                if fields.get("excludeSource") == Some(&Value::Bool(true)) {
                    if fields.get("kind").and_then(Value::as_str) == Some("countPermanents") {
                        fields.remove("excludeSource");
                        fields.insert("excludeEventObject".into(), Value::Bool(true));
                        *rebound += 1;
                    } else {
                        *refused += 1;
                    }
                }
                for child in fields.values_mut() {
                    rebind(child, rebound, refused);
                }
            }
            Value::Array(items) => {
                for item in items {
                    rebind(item, rebound, refused);
                }
            }
            _ => {}
        }
    }
    let (mut rebound, mut refused) = (0, 0);
    rebind(condition, &mut rebound, &mut refused);
    rebound > 0 && refused == 0
}

#[cfg(test)]
#[path = "generic_trigger_attempt_tests.rs"]
mod generic_trigger_attempt_tests;

#[cfg(test)]
#[path = "trigger_guard_condition_tests.rs"]
mod trigger_guard_condition_tests;

#[cfg(test)]
#[path = "trigger_guard_other_tests.rs"]
mod trigger_guard_other_tests;

#[cfg(test)]
#[path = "trigger_frame_event_tests.rs"]
mod trigger_frame_event_tests;

#[cfg(test)]
#[path = "player_action_trigger_tests.rs"]
mod player_action_trigger_tests;

#[cfg(test)]
#[path = "counter_event_trigger_tests.rs"]
mod counter_event_trigger_tests;

#[cfg(test)]
#[path = "damage_event_trigger_tests.rs"]
mod damage_event_trigger_tests;
