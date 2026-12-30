//! The permanents the other costs of one spell or ability take from its mana
//! payment.
//!
//! Mana abilities are activated before the costs of a spell or ability are
//! paid (CR 601.2g-h, 602.2b). A permanent tapped as a cost must still be
//! untapped then, so it makes no mana. A permanent sacrificed, returned,
//! exiled or marked as a cost must only still be there: it may make mana
//! first (a Mox sacrificed for bargain), unless making it takes the
//! permanent away (a Lotus Petal, CR 118.3).
use super::*;

/// Reserved permanents, by what their cost still allows them.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CostReservations {
    unusable: BTreeSet<String>,
    /// Only the permanents a mana ability of their own could take away: the
    /// others pay their cost whatever they make first.
    kept: BTreeSet<String>,
}

impl CostReservations {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Whether the permanent can pay nothing else at all.
    pub(super) fn contains(&self, instance_id: &str) -> bool {
        self.unusable.contains(instance_id)
    }

    /// Whether the permanent must still be on the battlefield once the mana
    /// is made.
    pub(super) fn keeps(&self, instance_id: &str) -> bool {
        self.kept.contains(instance_id)
    }

    pub(super) fn kept(&self) -> impl Iterator<Item = &String> {
        self.kept.iter()
    }

    pub(super) fn unusable(&self) -> &BTreeSet<String> {
        &self.unusable
    }

    pub(super) fn insert(&mut self, instance_id: String) {
        self.unusable.insert(instance_id);
    }

    pub(super) fn extend(&mut self, instance_ids: impl IntoIterator<Item = String>) {
        self.unusable.extend(instance_ids);
    }

    /// Reserves for a payer that moves these permanents before any mana is
    /// made: none of them makes mana.
    pub(super) fn paid_before_mana(costs: Vec<ReservedCost>) -> Self {
        costs.into_iter().map(|cost| cost.instance_id).collect()
    }
}

impl FromIterator<String> for CostReservations {
    fn from_iter<I: IntoIterator<Item = String>>(instance_ids: I) -> Self {
        Self {
            unusable: instance_ids.into_iter().collect(),
            kept: BTreeSet::new(),
        }
    }
}

impl<const N: usize> From<[String; N]> for CostReservations {
    fn from(instance_ids: [String; N]) -> Self {
        instance_ids.into_iter().collect()
    }
}

/// One permanent a cost names, and whether the cost taps it.
pub(super) struct ReservedCost {
    pub(super) instance_id: String,
    pub(super) taps: bool,
}

/// The permanents declared for the object choice `id` (`id` or `id:index`).
fn declared_permanents<'a>(
    targets: &'a BTreeMap<String, TargetRef>,
    id: &'a str,
) -> impl Iterator<Item = String> + 'a {
    targets
        .iter()
        .filter(move |(declared, _)| {
            declared
                .strip_prefix(id)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        })
        .filter_map(|(_, target)| match target {
            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
            _ => None,
        })
}

fn is_source(object: &Value) -> bool {
    matches!(value_kind(object), Some("self" | "abilitySource"))
}

/// The permanents one cost of an ability or of a spell's additional costs
/// takes. `source` is the permanent whose ability is activated, if any.
fn reserve_cost(
    cost: &Value,
    source: Option<&CardInstance>,
    targets: &BTreeMap<String, TargetRef>,
    reserved: &mut Vec<ReservedCost>,
) {
    let mut reserve = |instance_id: String, taps: bool| {
        reserved.push(ReservedCost { instance_id, taps });
    };
    let source_id = || source.map(|source| source.instance_id.clone());
    match value_kind(cost) {
        Some(
            kind @ ("tap"
            | "sacrificePermanent"
            | "returnPermanentToOwnersHand"
            | "exileObject"
            | "putCounters"),
        ) => {
            let object = match cost.get("permanent") {
                Some(permanent) => permanent,
                None => &cost["object"],
            };
            let taps = kind == "tap";
            if let Some(id) = object["id"].as_str() {
                declared_permanents(targets, id).for_each(|id| reserve(id, taps));
            } else if (is_source(object) || taps && object.is_null())
                && let Some(id) = source_id()
            {
                reserve(id, taps);
            }
        }
        Some("chosenObjectsCost") => {
            if let Some(choice) = cost["choice"].as_str() {
                let taps = cost["action"].as_str() == Some("tap");
                declared_permanents(targets, choice).for_each(|id| reserve(id, taps));
            }
        }
        Some("tapAttachedPermanent" | "sacrificeAttachedPermanent") => {
            if let Some(attached) = source.and_then(|source| source.attached_to.clone()) {
                reserve(attached, value_kind(cost) == Some("tapAttachedPermanent"));
            }
        }
        Some("payLoyalty" | "removeCounters" | "putCountersOnSource" | "exert" | "untap") => {
            if let Some(id) = source_id() {
                reserve(id, false);
            }
        }
        _ => {}
    }
}

/// The permanents a keyword cost takes (`apply_keyword_cost`): the parts of a
/// composite cost declare theirs under `target_id` and their index.
pub(super) fn reserve_keyword_cost(
    cost: &Value,
    target_id: &str,
    decisions: &BTreeMap<String, Value>,
    targets: &BTreeMap<String, TargetRef>,
    reserved: &mut Vec<ReservedCost>,
) {
    if value_kind(cost) == Some("compositeCost") {
        for (index, part) in cost["costs"].as_array().into_iter().flatten().enumerate() {
            let part_id = format!("{target_id}{index}");
            reserve_keyword_cost(part, &part_id, decisions, targets, reserved);
        }
        return;
    }
    let taps = value_kind(cost) == Some("tap");
    if let Some(TargetRef::Permanent { instance_id }) = targets.get(target_id) {
        reserved.push(ReservedCost {
            instance_id: instance_id.clone(),
            taps,
        });
    }
    // CR 701.4a: a beheld permanent is one its player controls.
    if value_kind(cost) == Some("behold") {
        reserved.extend(
            declared_ids(decisions.get(target_id))
                .into_iter()
                .map(|id| ReservedCost {
                    instance_id: id,
                    taps,
                }),
        );
    }
}

fn declared_ids(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(id)) => vec![id.clone()],
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

impl GameEngine {
    /// What the payment search may not use, for costs paid after the mana is
    /// made.
    pub(super) fn cost_reservations(&self, costs: Vec<ReservedCost>) -> CostReservations {
        let mut reservations = CostReservations::new();
        for ReservedCost { instance_id, taps } in costs {
            if taps {
                reservations.unusable.insert(instance_id);
            } else if self.making_mana_may_take_away(&instance_id) {
                reservations.kept.insert(instance_id);
            }
        }
        reservations
    }

    /// Whether a mana ability of the permanent might do more to it than tap
    /// it. The payment search never activates an ability that takes another
    /// permanent (`automatic_payment_capability`: it needs a decision).
    pub(super) fn making_mana_may_take_away(&self, instance_id: &str) -> bool {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return false;
        };
        let permanent = &self.state.players[player_index].battlefield[card_index];
        self.admitted_mana_programs(permanent)
            .map_or(true, |programs| {
                programs.iter().any(|program| {
                    let stays = |field: &str, kinds: &[&str]| {
                        program.rule[field]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .all(|part| value_kind(part).is_some_and(|kind| kinds.contains(&kind)))
                    };
                    !(stays("costs", &["tap", "payMana", "payLife"])
                        && stays("effects", &["addMana", "dealDamage", "loseLife"]))
                })
            })
    }

    /// The permanents an activation's costs name.
    pub(super) fn activation_reserved_costs(
        rule: &Value,
        source: Option<&CardInstance>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> Vec<ReservedCost> {
        let mut reserved = Vec::new();
        for cost in rule["costs"].as_array().into_iter().flatten() {
            reserve_cost(cost, source, targets, &mut reserved);
        }
        reserved
    }

    /// The permanents the costs of a cast other than its mana take: its
    /// additional, alternative and keyword costs (CR 601.2f-h).
    pub(super) fn casting_reservations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> CostReservations {
        self.cost_reservations(self.casting_reserved_costs(card, controller_id, decisions, targets))
    }

    /// Each permanent the costs of a cast other than its mana take.
    pub(super) fn casting_reserved_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> Vec<ReservedCost> {
        fn additional(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            targets: &BTreeMap<String, TargetRef>,
            reserved: &mut Vec<ReservedCost>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                if value_kind(cost) == Some("conditional") {
                    let holds =
                        engine.condition_value(&cost["condition"], controller_id, decisions);
                    let branch = &cost[if holds { "then" } else { "else" }];
                    additional(engine, branch, controller_id, decisions, targets, reserved);
                } else {
                    reserve_cost(cost, None, targets, reserved);
                }
            }
        }

        let mut reserved = Vec::new();
        for (id, value) in decisions {
            let taps = id.starts_with("conspireCreatures:")
                || id.starts_with("teamworkCreatures:")
                // CR 702.180b: the creature tapped for harmonize.
                || id == casting::HARMONIZE_TAP_DECISION;
            let stays = matches!(
                id.as_str(),
                "castingSacrifices"
                    | casting::KEPT_LANDS
                    | "alternativeSacrifice"
                    | "staticCastingSacrifice"
                    | "alternativeReturnPermanent"
            ) || keyword_programs::is_casualty_decision(id);
            if taps || stays {
                let ids = declared_ids(Some(value)).into_iter();
                reserved.extend(ids.map(|instance_id| ReservedCost { instance_id, taps }));
            }
        }
        for removal in decisions
            .get("staticCastingCounterRemoval")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            reserved.extend(removal["cardInstanceId"].as_str().map(|id| ReservedCost {
                instance_id: id.to_string(),
                taps: false,
            }));
        }
        keyword_programs::reserve_alternative_objects(decisions, &mut reserved);
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            let costs = &rule["declaration"]["additionalCosts"];
            additional(
                self,
                costs,
                controller_id,
                decisions,
                targets,
                &mut reserved,
            );
        }
        for (cost, id) in self.casting_keyword_costs(card, controller_id, decisions) {
            reserve_keyword_cost(&cost, &id, decisions, targets, &mut reserved);
        }
        reserved
    }

    /// The keyword costs of a cast that declare objects, each with the choice
    /// it declares them under.
    fn casting_keyword_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<(Value, String)> {
        let mut costs = Vec::new();
        costs.extend(keyword_programs::paid_kicker_keyword_cost(card, decisions));
        if decisions.get("useFlashback").and_then(Value::as_bool) == Some(true) {
            costs.extend(
                decisions
                    .get("effectiveFlashbackCost")
                    .or_else(|| flashback_cost(card))
                    .map(|cost| (cost.clone(), "flashbackCost".to_string())),
            );
        }
        for id in Self::escalate_cost_target_ids(card, decisions) {
            let rule_index = id.split(':').nth(1).and_then(|index| index.parse().ok());
            let rule = rule_index.and_then(|index: usize| card.printed_rules().get(index));
            costs.extend(rule.map(|rule| (rule["ability"]["cost"].clone(), id.clone())));
        }
        let hand = self.player_index(controller_id).ok();
        let hand = hand.map(|index| &self.state.players[index].hand);
        for spliced in declared_ids(decisions.get("splicedCards")) {
            let cost = hand
                .into_iter()
                .flatten()
                .find(|card| card.instance_id == spliced)
                .and_then(|card| splice_ability(&card.definition))
                .map(|ability| ability["cost"].clone());
            costs.extend(cost.map(|cost| (cost, format!("spliceCost:{spliced}"))));
        }
        costs
    }
}
