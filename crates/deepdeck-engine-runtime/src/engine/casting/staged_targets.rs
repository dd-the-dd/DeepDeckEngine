//! Multi-object target slots a cast action stages to the cast itself.
//!
//! CR 601.2b-c: a spell's modes and the value of X are announced first, then
//! its targets are chosen; the total cost is locked only afterwards (601.2f).
//! A target slot that names a set of objects (`up to X target cards from
//! graveyards`) has exponentially many selections, so a priority action that
//! enumerated them would flood the action list. Such a slot is staged instead:
//! the cast action carries the earlier announcements and marks the slot in
//! `stagedTargets`, and the decision provider chooses its objects when the
//! action is applied, before any cost is determined or paid. The action is
//! offered only when that many legal targets exist (CR 601.2c, 700.2).
//!
//! A slot is staged only when its maximum is a variable (X) or a literal
//! above two, and no other casting decision or cost reads its objects: no selection constraint, no distinct-target relation, no
//! target-count cost (strive), and no static targeting cost change that one
//! of its candidates would trigger. Every other slot is still enumerated. An
//! action that already names a staged slot's objects (the legacy shape) is
//! validated against the same candidates instead.

use super::super::*;

/// The decision marking the target slots a cast action stages.
pub(in crate::engine) use deepdeck_engine_state::STAGED_TARGETS;

/// The largest literal target count still enumerated in legal actions.
const LITERAL_ENUMERATED_TARGETS: i32 = 2;

/// Most selection previews offered to index-based providers; a direct card
/// response may name any legal selection.
const SELECTION_PREVIEWS: usize = 128;

/// What target staging needs to know about the cast being declared.
#[derive(Clone, Copy)]
pub(in crate::engine) struct TargetStaging<'a> {
    /// The card being cast: on the stack once targets are chosen (CR
    /// 601.2a), so never one of its own card targets.
    pub(in crate::engine) casting_card_id: Option<&'a str>,
    /// What the staged targets are judged against.
    pub(in crate::engine) source: TargetingSource<'a>,
}

/// The object whose characteristics judge a declared target (CR 702.16b):
/// the spell itself, or the source of an activated or triggered ability. An
/// ability is declared through a definition without mana cost, which says
/// nothing of its source's colors.
#[derive(Clone, Copy)]
pub(in crate::engine) struct TargetingSource<'a> {
    definition: &'a CardDefinition,
    kind: ProtectionSourceDomain,
}

impl<'a> TargetingSource<'a> {
    pub(in crate::engine) fn spell(definition: &'a CardDefinition) -> Self {
        Self {
            definition,
            kind: ProtectionSourceDomain::Spell,
        }
    }

    /// The same kind as a resolving ability's (`targeting.rs`).
    pub(in crate::engine) fn ability(definition: &'a CardDefinition) -> Self {
        Self {
            definition,
            kind: ProtectionSourceDomain::Permanent,
        }
    }
}

/// One staged slot as the applied cast sees it.
struct StagedSlot<'a> {
    rule: &'a Value,
    decision_index: usize,
    id: String,
    minimum: usize,
    maximum: usize,
    candidates: Vec<TargetRef>,
}

/// Whether `value` names the target slot `id` (bare or with an ordinal).
fn references_slot(value: &Value, id: &str, skip: Option<&Value>) -> bool {
    if skip.is_some_and(|skipped| std::ptr::eq(skipped, value)) {
        return false;
    }
    match value {
        Value::String(text) => {
            text == id
                || text
                    .strip_prefix(id)
                    .is_some_and(|suffix| suffix.starts_with(':'))
        }
        Value::Array(values) => values.iter().any(|item| references_slot(item, id, skip)),
        Value::Object(map) => map.values().any(|item| references_slot(item, id, skip)),
        _ => false,
    }
}

/// The static half of the staging test: the slot chooses a set of objects
/// and no other casting decision, cost or relation reads them before the
/// spell resolves.
pub(in crate::engine) fn slot_is_stageable(
    card: &CardDefinition,
    rule: &Value,
    decision: &Value,
) -> bool {
    let Some(id) = decision["id"].as_str() else {
        return false;
    };
    if value_kind(decision) != Some("chooseTargets")
        || decision.get("selectionConstraint").is_some()
        || decision.get("distinctFrom").is_some()
        // A literal bound of at most two has at most quadratically many
        // selections; such a slot stays enumerated with the other targets.
        || integer_value(&decision["maximum"]).is_some_and(|maximum| maximum <= LITERAL_ENUMERATED_TARGETS)
    {
        return false;
    }
    // Strive (CR 702.111) prices each target beyond the first.
    let two_targets = BTreeMap::from([
        (
            format!("{id}:0"),
            TargetRef::Card {
                instance_id: String::new(),
            },
        ),
        (
            format!("{id}:1"),
            TargetRef::Card {
                instance_id: String::new(),
            },
        ),
    ]);
    if !casting_cost::own_target_count_increases(card, &two_targets).is_empty() {
        return false;
    }
    // Only the spell's effects, read while it resolves, may name the slot.
    card.printed_rules().iter().all(|other| {
        if !std::ptr::eq(other, rule) {
            return !references_slot(other, id, None);
        }
        other.as_object().is_none_or(|fields| {
            fields
                .iter()
                .filter(|(key, _)| key.as_str() != "effects")
                .all(|(_, field)| !references_slot(field, id, Some(decision)))
        })
    })
}

impl GameEngine {
    /// Whether `target` may be declared for `source` under `controller_id`:
    /// protection, hexproof and static targeting prohibitions (CR 115.4,
    /// 702.11, 702.16).
    pub(in crate::engine) fn declared_target_is_legal(
        &self,
        source: TargetingSource<'_>,
        controller_id: &str,
        target: &TargetRef,
    ) -> bool {
        let card = source.definition;
        match target {
            TargetRef::Permanent { instance_id } => self
                .permanent_position(instance_id)
                .map(|(player_index, card_index)| {
                    let permanent = &self.state.players[player_index].battlefield[card_index];
                    !self.permanent_is_protected_from_source(permanent, card, source.kind)
                        && !self.permanent_is_protected_from_player(permanent, controller_id)
                        && !self.static_targeting_prohibited(
                            permanent,
                            controller_id,
                            card,
                            source.kind == ProtectionSourceDomain::Spell,
                        )
                        && !(permanent.controller != controller_id
                            && !self.hexproof_is_ignored_for(permanent, controller_id)
                            && self.permanent_has_hexproof_from_own_colors_against(permanent, card))
                        && !(permanent.controller != controller_id
                            && self.permanent_has_keyword(permanent, "protectionFromOpponents"))
                        && (permanent.controller == controller_id
                            || self.hexproof_is_ignored_for(permanent, controller_id)
                            || !self.temporary_hexproof_from_card_for_permanent(permanent, card))
                })
                .unwrap_or(true),
            TargetRef::Player { player_id } => {
                player_id == controller_id
                    || !self.temporary_hexproof_from_card_for_player(player_id, card)
            }
            TargetRef::Card { .. } | TargetRef::StackObject { .. } => true,
        }
    }

    /// The legal targets a staged slot can choose among under `decisions`,
    /// or `None` when its candidates are not objects a card selection names.
    fn staged_slot_candidates(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decision: &Value,
        decisions: &BTreeMap<String, Value>,
        staging: TargetStaging<'_>,
    ) -> Option<Vec<TargetRef>> {
        let candidates = self.selection_candidates_with_decisions(
            controller_id,
            &decision["candidates"],
            decisions,
            true,
        )?;
        if !candidates
            .iter()
            .all(|target| matches!(target, TargetRef::Permanent { .. } | TargetRef::Card { .. }))
        {
            return None;
        }
        Some(
            candidates
                .into_iter()
                .filter(|target| {
                    !matches!(
                        target,
                        TargetRef::Card { instance_id } | TargetRef::Permanent { instance_id }
                            if Some(instance_id.as_str()) == staging.casting_card_id
                    )
                })
                .filter(|target| {
                    self.declared_target_is_legal(staging.source, controller_id, target)
                })
                .collect(),
        )
    }

    /// The targeting cost changes of a cast declaring `targets` (CR 601.2f).
    fn targeting_cost_changes(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) -> (i32, i32, i32, Vec<String>) {
        let aura = type_line_contains(&card.type_line, "Aura")
            .then(|| {
                self.targeting_cost_reduction(
                    controller_id,
                    "reduceAuraTargetingCasting",
                    targets,
                    None,
                )
            })
            .unwrap_or(0);
        let (static_reduction, static_increases) =
            self.spell_targeting_cost_adjustment(controller_id, card, targets);
        (
            self.own_targeting_casting_cost_reduction(card, controller_id, targets),
            aura,
            static_reduction,
            static_increases,
        )
    }

    /// Stages the slot `decision` of `assignment` when its selection cannot
    /// change anything read before the spell resolves. Returns the staged
    /// declaration (`Some(None)` when too few legal targets exist), or
    /// `None` when the slot must be enumerated.
    pub(in crate::engine) fn stage_target_slot(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        rule: &Value,
        decision: &Value,
        assignment: &CastingDeclaration,
        minimum: usize,
        maximum: usize,
        staging: TargetStaging<'_>,
    ) -> Option<Option<CastingDeclaration>> {
        let id = decision["id"].as_str()?;
        if !slot_is_stageable(card, rule, decision) {
            return None;
        }
        let candidates = self.staged_slot_candidates(
            card,
            controller_id,
            decision,
            &assignment.decisions,
            staging,
        )?;
        // Every target-reading cost change fires on "any target", so it is
        // invariant over the slot's selections exactly when choosing every
        // candidate changes nothing.
        let mut every_candidate = assignment.targets.clone();
        every_candidate.extend(
            candidates
                .iter()
                .enumerate()
                .map(|(index, target)| (format!("{id}:{index}"), target.clone())),
        );
        if self.targeting_cost_changes(card, controller_id, &assignment.targets)
            != self.targeting_cost_changes(card, controller_id, &every_candidate)
        {
            return None;
        }
        // CR 601.2c, 700.2: the slot needs its minimum of legal targets.
        if maximum < minimum || candidates.len() < minimum {
            return Some(None);
        }
        let mut staged = assignment.clone();
        let marker = staged
            .decisions
            .entry(STAGED_TARGETS.to_string())
            .or_insert_with(|| Value::Object(Default::default()));
        marker
            .as_object_mut()?
            .insert(id.to_string(), Value::Bool(true));
        Some(Some(staged))
    }

    /// The definition whose spell rules declared `action`'s targets.
    fn staged_target_definition(
        action: &LegalAction,
        source_definition: &CardDefinition,
    ) -> Option<CardDefinition> {
        if action.decisions.get("fused").and_then(Value::as_bool) == Some(true) {
            return fused_split_definition(source_definition);
        }
        if let Some(face_index) = action
            .decisions
            .get("splitFaceIndex")
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
        {
            return split_face_definitions(source_definition)
                .get(face_index)
                .cloned();
        }
        Some(source_definition.clone())
    }

    fn staged_slot<'a>(
        &self,
        action: &LegalAction,
        definition: &'a CardDefinition,
        id: &str,
    ) -> Result<StagedSlot<'a>, EngineError> {
        let (rule, decision_index, decision) = definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .find_map(|rule| {
                rule["declaration"]["decisions"]
                    .as_array()?
                    .iter()
                    .enumerate()
                    .find(|(_, decision)| decision["id"].as_str() == Some(id))
                    .map(|(index, decision)| (rule, index, decision))
            })
            .ok_or_else(|| EngineError::new(format!("staged target slot {id} is not declared")))?;
        if !slot_is_stageable(definition, rule, decision) {
            return Err(EngineError::new(format!(
                "target slot {id} cannot be chosen while casting"
            )));
        }
        let controller_id = action.player_id.as_str();
        if decision.get("condition").is_some_and(|condition| {
            !self.condition_value(condition, controller_id, &action.decisions)
        }) {
            return Err(EngineError::new(format!(
                "staged target slot {id} belongs to an unchosen mode"
            )));
        }
        let bound = |field: &str| {
            self.numeric_expression_with_source_and_decisions(
                &decision[field],
                controller_id,
                None,
                &action.decisions,
            )
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new(format!("staged target slot {id} has no {field}")))
        };
        let (minimum, maximum) = (bound("minimum")?, bound("maximum")?);
        let candidates = self
            .staged_slot_candidates(
                definition,
                controller_id,
                decision,
                &action.decisions,
                TargetStaging {
                    casting_card_id: action.card_instance_id.as_deref(),
                    source: TargetingSource::spell(definition),
                },
            )
            .ok_or_else(|| {
                EngineError::new(format!(
                    "staged target slot {id} has unsupported candidates"
                ))
            })?;
        Ok(StagedSlot {
            rule,
            decision_index,
            id: id.to_string(),
            minimum,
            maximum: maximum.min(candidates.len()),
            candidates,
        })
    }

    /// The cast `action` with the staged slot `slot` naming `selection`,
    /// checked against the slot's legal targets and bounds.
    fn name_staged_slot(
        &self,
        action: &LegalAction,
        slot: &StagedSlot<'_>,
        selection: &[TargetRef],
    ) -> Result<LegalAction, EngineError> {
        let id = &slot.id;
        if selection.len() < slot.minimum || selection.len() > slot.maximum {
            return Err(EngineError::new(format!(
                "{id} requires {}..={} target(s), received {}",
                slot.minimum,
                slot.maximum,
                selection.len()
            )));
        }
        for (index, target) in selection.iter().enumerate() {
            if !slot.candidates.contains(target) {
                return Err(EngineError::new(format!(
                    "{id} names an object that is not a legal target"
                )));
            }
            if selection[..index].contains(target) {
                return Err(EngineError::new(format!(
                    "{id} names the same target twice"
                )));
            }
        }
        let mut named = action.clone();
        let owned_by_slot = |target_id: &str| {
            target_legality::owning_target_slot(slot.rule, target_id) == Some(id.as_str())
        };
        named
            .targets
            .retain(|target_id, _| !owned_by_slot(target_id));
        named
            .target_order
            .retain(|target_id| !owned_by_slot(target_id));
        named.decisions.insert(
            id.clone(),
            Value::Array(
                selection
                    .iter()
                    .map(|target| serde_json::to_value(target).unwrap_or(Value::Null))
                    .collect(),
            ),
        );
        let target_ids = (0..selection.len())
            .map(|index| {
                if selection.len() == 1 {
                    id.clone()
                } else {
                    format!("{id}:{index}")
                }
            })
            .collect::<Vec<_>>();
        for (target_id, target) in target_ids.iter().zip(selection) {
            self.capture_target_incarnation(&mut named.decisions, target_id, target)?;
            named.targets.insert(target_id.clone(), target.clone());
        }
        self.validate_target_cost_programs(
            &action.player_id,
            &target_ids
                .iter()
                .cloned()
                .zip(selection.iter().cloned())
                .collect(),
        )?;
        // Targets are declared in the order of their decisions (CR 601.2c).
        let declared_index = |target_id: &str| {
            target_legality::owning_target_slot(slot.rule, target_id).and_then(|owner| {
                slot.rule["declaration"]["decisions"]
                    .as_array()?
                    .iter()
                    .position(|decision| decision["id"].as_str() == Some(owner))
            })
        };
        let position = named
            .target_order
            .iter()
            .position(|target_id| {
                declared_index(target_id).is_none_or(|index| index > slot.decision_index)
            })
            .unwrap_or(named.target_order.len());
        named
            .target_order
            .splice(position..position, target_ids.iter().cloned());
        let marker_empty = named
            .decisions
            .get_mut(STAGED_TARGETS)
            .and_then(Value::as_object_mut)
            .map(|marker| {
                marker.remove(id);
                marker.is_empty()
            })
            .unwrap_or(false);
        if marker_empty {
            named.decisions.remove(STAGED_TARGETS);
        }
        Ok(named)
    }

    fn staged_slot_ids(action: &LegalAction) -> Vec<String> {
        action
            .decisions
            .get(STAGED_TARGETS)
            .and_then(Value::as_object)
            .map(|marker| marker.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Chooses the objects of every target slot `action` stages (CR
    /// 601.2c), before its total cost is determined. Returns the action
    /// with each slot named, or `None` when it stages none.
    pub(in crate::engine) fn choose_staged_spell_targets(
        &mut self,
        action: &LegalAction,
        source_definition: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<LegalAction>, EngineError> {
        let ids = Self::staged_slot_ids(action);
        if ids.is_empty() {
            return Ok(None);
        }
        let definition = Self::staged_target_definition(action, source_definition)
            .ok_or_else(|| EngineError::new("the staged cast face is no longer available"))?;
        let mut named = action.clone();
        for id in ids {
            let slot = self.staged_slot(&named, &definition, &id)?;
            let selection = if let Some(requested) = named.decisions.get(&id) {
                // An action naming the slot's targets is checked, not asked.
                requested
                    .as_array()
                    .and_then(|targets| {
                        targets
                            .iter()
                            .map(|target| serde_json::from_value::<TargetRef>(target.clone()).ok())
                            .collect::<Option<Vec<_>>>()
                    })
                    .ok_or_else(|| EngineError::new(format!("{id} names malformed targets")))?
            } else if slot.maximum == 0 {
                Vec::new()
            } else if slot.minimum == slot.candidates.len() {
                // With no alternative there is nothing to choose.
                slot.candidates.clone()
            } else {
                self.request_staged_targets(&named, &slot, provider)?
            };
            named = self.name_staged_slot(&named, &slot, &selection)?;
        }
        Ok(Some(named))
    }

    fn request_staged_targets(
        &mut self,
        action: &LegalAction,
        slot: &StagedSlot<'_>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<TargetRef>, EngineError> {
        let instance_id = |target: &TargetRef| match target {
            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                instance_id.clone()
            }
            TargetRef::Player { player_id } => player_id.clone(),
            TargetRef::StackObject { stack_id } => stack_id.clone(),
        };
        let candidate_ids = slot.candidates.iter().map(instance_id).collect::<Vec<_>>();
        let id = &slot.id;
        let source_id = action.card_instance_id.clone().unwrap_or_default();
        let source = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id))
            .cloned();
        let source_name = source.as_ref().map_or_else(
            || "the spell".to_string(),
            |card| card.definition.name.clone(),
        );
        // Previews spread over every allowed size, largest first.
        let sizes = (slot.minimum..=slot.maximum).rev().collect::<Vec<_>>();
        let quota = SELECTION_PREVIEWS.div_ceil(sizes.len().max(1));
        let options = sizes
            .into_iter()
            .flat_map(|size| Self::resolution_selections(&candidate_ids, size, quota))
            .take(SELECTION_PREVIEWS)
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("castingTargets:{source_id}:{id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: action.player_id.clone(),
                label: if selection.is_empty() {
                    "Choose no targets".to_string()
                } else {
                    format!(
                        "Target {}",
                        selection
                            .iter()
                            .map(|instance_id| self.card_name_for_instance(instance_id))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                },
                card_instance_id: action.card_instance_id.clone(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    id.clone(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("castingTargets:{source_id}:{id}"),
            kind: DecisionKind::ResolutionChoice,
            player_id: action.player_id.clone(),
            source_card: source,
            source_card_instance_id: action.card_instance_id.clone(),
            choice: Some(DecisionChoice::CardSelection {
                decision_id: id.clone(),
                candidate_card_instance_ids: candidate_ids.clone(),
                minimum: slot.minimum,
                maximum: slot.maximum,
                prompt: format!(
                    "Choose {}..={} target(s) for {source_name}",
                    slot.minimum, slot.maximum
                ),
                set_constraints: Vec::new(),
            }),
            options,
        };
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        self.check_quantity_failure()?;
        let selected = provider
            .choose_card_instance_ids(&self.state, &self.state.addressed_request(&request))?;
        validate_decision_card_instance_ids(&request, &selected)?;
        Ok(selected
            .iter()
            .filter_map(|selected| {
                candidate_ids
                    .iter()
                    .position(|candidate| candidate == selected)
                    .map(|index| slot.candidates[index].clone())
            })
            .collect())
    }

    /// The cast `action` with `requested` (serialized targets) naming the
    /// staged slot `id`, when it is a legal choice: the explicit-targets
    /// request shape of canonical casts.
    pub(in crate::engine) fn name_staged_target_slot(
        &self,
        action: &LegalAction,
        source_definition: &CardDefinition,
        id: &str,
        requested: &Value,
    ) -> Option<LegalAction> {
        if !Self::staged_slot_ids(action)
            .iter()
            .any(|staged| staged == id)
        {
            return None;
        }
        let definition = Self::staged_target_definition(action, source_definition)?;
        let slot = self.staged_slot(action, &definition, id).ok()?;
        let selection = requested
            .as_array()?
            .iter()
            .map(|target| serde_json::from_value::<TargetRef>(target.clone()).ok())
            .collect::<Option<Vec<_>>>()?;
        self.name_staged_slot(action, &slot, &selection).ok()
    }
}
