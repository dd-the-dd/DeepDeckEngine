//! `payChosenObjects`: several objects the payer chooses while a resolution
//! cost is paid, acted on together (CR 118.3): `sacrifice two Mountains`,
//! `discard two cards`, `return three basic lands you control to their
//! owner's hand`, `sacrifice any number of creatures with total power 12 or
//! greater`, `exile two cards from your graveyard`.
//!
//! The cost states the candidate filter (`where`), the number of chosen
//! objects (`minimum`, and `maximum` or every payable candidate) and the
//! constraints the whole chosen set satisfies (`setConstraints`, read by the
//! shared selection validator). Each prepared option is one complete legal
//! set, or the question that asks for one when they are too many to list;
//! commitment rechecks every member before the action is performed on
//! the whole set. An unpayable set is never paid with other objects.
use super::asked_objects::{asked_objects_option, cost_object_choice};
use super::*;

/// The cost kind this module prepares and commits.
pub(super) const CHOSEN_SET_COST: &str = "payChosenObjects";

/// The decision key of a prepared option: the chosen object ids.
pub(super) const CHOSEN_SET_DECISION: &str = "costChosenObjects";

/// The largest chosen set a resolution cost enumerates.
const MAX_CHOSEN_SET_OBJECTS: i64 = 64;

/// The action performed on every chosen object, with the zone its
/// candidates are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChosenSetAction {
    Sacrifice,
    ReturnToHand,
    Tap,
    Discard,
    /// Cards exiled from the payer's hand or graveyard.
    Exile,
}

impl ChosenSetAction {
    fn from_ir(action: Option<&str>) -> Option<Self> {
        Some(match action? {
            "sacrifice" => Self::Sacrifice,
            "returnToOwnersHand" => Self::ReturnToHand,
            "tap" => Self::Tap,
            "discard" => Self::Discard,
            "exile" => Self::Exile,
            _ => return None,
        })
    }

    const fn acts_on_permanents(self) -> bool {
        matches!(self, Self::Sacrifice | Self::ReturnToHand | Self::Tap)
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Sacrifice => "Sacrifice",
            Self::ReturnToHand => "Return",
            Self::Tap => "Tap",
            Self::Discard => "Discard",
            Self::Exile => "Exile",
        }
    }
}

/// The card zone of a card action: a discard is from the hand; an exile
/// names the hand or the graveyard. A permanent action names no zone.
fn card_zone(cost: &Value, action: ChosenSetAction) -> Option<&'static str> {
    match (action, cost["zone"].as_str()) {
        (ChosenSetAction::Discard, Some("hand")) => Some("hand"),
        (ChosenSetAction::Exile, Some("hand")) => Some("hand"),
        (ChosenSetAction::Exile, Some("graveyard")) => Some("graveyard"),
        _ => None,
    }
}

/// The chosen count bounds: `minimum` and, when stated, `maximum`.
fn count_bounds(cost: &Value) -> Option<(usize, Option<usize>)> {
    let minimum = cost["minimum"]
        .as_i64()
        .filter(|minimum| (0..=MAX_CHOSEN_SET_OBJECTS).contains(minimum))?;
    let maximum =
        match &cost["maximum"] {
            Value::Null => None,
            value => Some(value.as_i64().filter(|maximum| {
                *maximum >= minimum.max(1) && *maximum <= MAX_CHOSEN_SET_OBJECTS
            })?),
        };
    Some((
        usize::try_from(minimum).ok()?,
        maximum.and_then(|maximum| usize::try_from(maximum).ok()),
    ))
}

/// `Some(valid)` for a `payChosenObjects` cost, `None` for any other kind.
pub(super) fn chosen_set_cost_supported(cost: &Value) -> Option<bool> {
    if value_kind(cost) != Some(CHOSEN_SET_COST) {
        return None;
    }
    let Some(action) = ChosenSetAction::from_ir(cost["action"].as_str()) else {
        return Some(false);
    };
    let zone_valid = if action.acts_on_permanents() {
        cost.get("zone").is_none()
    } else {
        card_zone(cost, action).is_some()
    };
    let constraints_valid = cost.get("setConstraints").is_none_or(|constraints| {
        constraints.as_array().is_some_and(|constraints| {
            !constraints.is_empty()
                && constraints
                    .iter()
                    .all(object_predicate_eval::set_constraint_supported)
        })
    });
    Some(
        zone_valid
            && constraints_valid
            && count_bounds(cost).is_some()
            && cost
                .get("where")
                .is_some_and(|filter| filter.is_null() || card_filter_supported(filter))
            && cost.get("excludeSource").is_none_or(Value::is_boolean),
    )
}

/// The resource a chosen-set cost consumes (one per sequence part).
pub(super) fn chosen_set_cost_resource(cost: &Value) -> Option<CostResource> {
    if value_kind(cost) != Some(CHOSEN_SET_COST) {
        return None;
    }
    let action = ChosenSetAction::from_ir(cost["action"].as_str())?;
    Some(match card_zone(cost, action) {
        Some("hand") => CostResource::Hand,
        Some(_) => CostResource::Graveyard,
        None => CostResource::Battlefield,
    })
}

impl GameEngine {
    /// The candidates a chosen-set cost may act on, in zone order.
    fn chosen_set_candidates(
        &self,
        cost: &Value,
        action: ChosenSetAction,
        player_id: &str,
        source: &StackObject,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<String>, EngineError> {
        let filter = &cost["where"];
        let exclude_source = cost["excludeSource"].as_bool() == Some(true);
        if action.acts_on_permanents() {
            return Ok(self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|permanent| {
                    self.permanent_can_pay_chosen_set_cost(permanent, action, player_id)
                        && !(exclude_source && permanent.instance_id == source.card.instance_id)
                        && (filter.is_null()
                            || self.permanent_matches_target_filter_with_decisions(
                                permanent, filter, player_id, decisions,
                            ))
                })
                .map(|permanent| permanent.instance_id.clone())
                .collect());
        }
        let player_index = self.player_index(player_id)?;
        let player = &self.state.players[player_index];
        let cards = match card_zone(cost, action) {
            Some("hand") => &player.hand,
            Some("graveyard") => &player.graveyard,
            _ => {
                return Err(EngineError::new(
                    "chosen card cost requires the payer's hand or graveyard",
                ));
            }
        };
        Ok(cards
            .iter()
            .filter(|card| {
                !(exclude_source && card.instance_id == source.card.instance_id)
                    && (filter.is_null()
                        || self.card_matches_target_filter(card, filter, decisions))
            })
            .map(|card| card.instance_id.clone())
            .collect())
    }

    /// A permanent the payer controls that this action can be performed on:
    /// not phased out; a sacrificed permanent can be sacrificed, a tapped
    /// one is untapped, a returned one is not kept by a static prohibition.
    fn permanent_can_pay_chosen_set_cost(
        &self,
        permanent: &CardInstance,
        action: ChosenSetAction,
        player_id: &str,
    ) -> bool {
        permanent.controller == player_id
            && !permanent.flags.get("phasedOut").copied().unwrap_or(false)
            && match action {
                ChosenSetAction::Sacrifice => self.permanent_can_be_sacrificed(permanent),
                ChosenSetAction::Tap => !permanent.tapped,
                ChosenSetAction::ReturnToHand => {
                    !self.static_modifier_applies_to("cantBeBeamedUp", permanent)
                }
                ChosenSetAction::Discard | ChosenSetAction::Exile => false,
            }
    }

    /// Every complete legal set, smallest first, or the one option that asks
    /// for the set when they are too many. A set satisfies every set constraint of the cost.
    pub(super) fn prepare_chosen_set_cost_options(
        &self,
        cost: &Value,
        player_id: &str,
        source: &StackObject,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<LegalAction>, EngineError> {
        if value_kind(cost) != Some(CHOSEN_SET_COST) {
            return Ok(Vec::new());
        }
        if chosen_set_cost_supported(cost) != Some(true) {
            return Err(EngineError::new(
                "unsupported chosen-objects resolution cost",
            ));
        }
        let action = ChosenSetAction::from_ir(cost["action"].as_str())
            .ok_or_else(|| EngineError::new("chosen-objects cost has no action"))?;
        let (minimum, maximum) = count_bounds(cost)
            .ok_or_else(|| EngineError::new("chosen-objects cost has no bounded count"))?;
        let candidates = self.chosen_set_candidates(cost, action, player_id, source, decisions)?;
        let maximum = maximum.unwrap_or(candidates.len()).min(candidates.len());
        let constraints = cost.get("setConstraints");
        let stated = self.stated_set_constraints(&candidates, constraints);
        let choice = cost_object_choice(
            candidates,
            minimum,
            maximum,
            stated,
            format!("{} the chosen objects", action.label()),
        );
        let selections = match choice.sets(SetOrder::FewestFirst) {
            ObjectSets::Listed(selections) => selections,
            ObjectSets::Asked => {
                return Ok(vec![asked_objects_option(source, player_id, &choice)]);
            }
        };
        let options = selections
            .into_iter()
            .filter(|selection| {
                constraints
                    .is_none_or(|constraints| self.selection_satisfies(selection, constraints))
            })
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("resolutionCost:{}:set:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: format!("{} {} object(s)", action.label(), selection.len()),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    CHOSEN_SET_DECISION.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                // Objects chosen to pay a cost are never Magic targets.
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect();
        Ok(options)
    }

    /// Pays a prepared chosen set: every member is rechecked against the
    /// cost, then the action is performed on the whole set. Returns `false`
    /// for any other cost kind.
    pub(super) fn commit_chosen_set_cost_payment(
        &mut self,
        cost: &Value,
        payment: &LegalAction,
        source: &StackObject,
        decisions: &BTreeMap<String, Value>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<bool, EngineError> {
        if value_kind(cost) != Some(CHOSEN_SET_COST) {
            return Ok(false);
        }
        let Some(selected) = payment.decisions.get(CHOSEN_SET_DECISION) else {
            return Ok(false);
        };
        if payment.kind != ActionKind::ChooseResolution
            || payment.card_instance_id.as_deref() != Some(source.card.instance_id.as_str())
        {
            return Err(EngineError::new("invalid prepared chosen-objects payment"));
        }
        let selected = selected
            .as_array()
            .ok_or_else(|| EngineError::new("prepared chosen-objects payment has no set"))?
            .iter()
            .map(|id| {
                id.as_str()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| EngineError::new("prepared chosen object has no identity"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let action = ChosenSetAction::from_ir(cost["action"].as_str())
            .ok_or_else(|| EngineError::new("chosen-objects cost has no action"))?;
        let player_id = payment.player_id.clone();
        let (minimum, maximum) = count_bounds(cost)
            .ok_or_else(|| EngineError::new("chosen-objects cost has no bounded count"))?;
        let distinct = selected.iter().collect::<BTreeSet<_>>().len() == selected.len();
        let candidates = self.chosen_set_candidates(cost, action, &player_id, source, decisions)?;
        if !distinct
            || selected.len() < minimum
            || maximum.is_some_and(|maximum| selected.len() > maximum)
            || !selected.iter().all(|id| candidates.contains(id))
            || cost
                .get("setConstraints")
                .is_some_and(|constraints| !self.selection_satisfies(&selected, constraints))
        {
            return Err(EngineError::new(
                "prepared chosen-objects payment is no longer payable",
            ));
        }
        match action {
            ChosenSetAction::Sacrifice => {
                self.sacrifice_permanents_as_cost(
                    &player_id,
                    &source.card.instance_id,
                    &selected,
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
            }
            ChosenSetAction::Tap => {
                for instance_id in &selected {
                    let tapped = self.tap_permanent(instance_id)?.ok_or_else(|| {
                        EngineError::new("a tapped permanent cannot pay a tap cost")
                    })?;
                    self.enqueue_permanent_tapped_triggers(&tapped);
                }
            }
            ChosenSetAction::ReturnToHand => {
                for instance_id in &selected {
                    self.return_permanent_to_hand(instance_id)?;
                }
            }
            ChosenSetAction::Discard => {
                for instance_id in &selected {
                    self.discard_card_as_cost_with(
                        &player_id,
                        instance_id,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                }
            }
            ChosenSetAction::Exile => {
                let zone = card_zone(cost, action).unwrap_or_default();
                for instance_id in &selected {
                    if !self.move_card_to_exile(instance_id, zone, &player_id, "cost")? {
                        return Err(EngineError::new(
                            "a chosen exiled card is no longer in the payer's zone",
                        ));
                    }
                }
            }
        }
        Ok(true)
    }
}
