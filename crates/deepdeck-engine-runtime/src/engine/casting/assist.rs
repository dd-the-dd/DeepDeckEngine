//! Assist (CR 702.132): another player may pay generic mana of the spell.
//!
//! A cast is offered with the help of each other player whose mana can make
//! it payable. While it is cast, before its caster pays, that player chooses
//! how much generic mana to pay, from nothing to all they can (CR 601.2g-h);
//! the caster then pays what is left. When the caster cannot, the cast is
//! refused and reversed like any other illegal one (CR 732.1).
use super::super::*;
use mana_discovery_session::ManaDiscoverySession;

/// The player a cast is made with the help of.
const HELPER: &str = "assistPlayerId";
/// The mana costs the caster and the helper share.
const SHARED_COSTS: &str = "assistManaCosts";
/// The most generic mana the helper can pay.
const MAXIMUM: &str = "assistMaximum";
/// The helper's answer: the generic mana paid.
const AMOUNT: &str = "assistAmount";

/// How a cast is paid when its helper pays all the generic mana they can.
pub(in crate::engine) struct AssistedPayment {
    helper_index: usize,
    maximum: i32,
    payment: ManaPayment,
    convoke_sources: Vec<String>,
}

/// What a cast pays with mana, as the legal actions read it.
pub(in crate::engine) struct CastManaBill<'a> {
    pub(in crate::engine) player_index: usize,
    pub(in crate::engine) card: &'a CardDefinition,
    pub(in crate::engine) mana_costs: &'a [String],
    pub(in crate::engine) reserved: &'a CostReservations,
    pub(in crate::engine) payment_zone: &'a str,
    pub(in crate::engine) convoke_count: usize,
}

pub(in crate::engine) fn has_assist(card: &CardDefinition) -> bool {
    printed_keyword_abilities(card).any(|ability| value_kind(ability) == Some("assist"))
}

/// `mana_costs` once `amount` of their generic mana is paid.
fn costs_after_help(mana_costs: &[String], amount: i32) -> Option<Vec<String>> {
    let mut requirement = ManaRequirement::default();
    for mana_cost in mana_costs {
        requirement.add(&parse_mana_requirement(mana_cost)?);
    }
    if amount > requirement.generic {
        return None;
    }
    requirement.generic -= amount;
    Some(vec![requirement.as_mana_cost()])
}

/// Writes a mana payment into a cast, in place of the one it declared.
fn declare_payment(action: &mut LegalAction, payment: &ManaPayment, convoke_sources: &[String]) {
    let decisions = &mut action.decisions;
    decisions.insert("manaPayment".to_string(), mana_payment_decision(payment));
    decisions.remove("manaPoolPayment");
    if !payment.pool_indices.is_empty() {
        decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
    }
    decisions.remove("convokeSources");
    if !convoke_sources.is_empty() {
        decisions.insert("convokeSources".to_string(), json!(convoke_sources));
    }
    let improvise_sources = decisions
        .get("improviseSources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    action.payment_sources = payment
        .activations
        .iter()
        .map(|activation| activation.source_id.clone())
        .chain(improvise_sources)
        .chain(convoke_sources.iter().cloned())
        .collect();
}

impl GameEngine {
    /// The most mana a spell's declarations may count on: its caster's, and
    /// with assist the mana of the best helper too.
    pub(in crate::engine) fn casting_mana_budget(
        &self,
        controller_id: &str,
        spending_card: Option<&CardDefinition>,
        budget: &mut dyn FnMut(&str) -> Result<usize, EngineError>,
    ) -> Result<usize, EngineError> {
        let own = budget(controller_id)?;
        if !spending_card.is_some_and(has_assist) {
            return Ok(own);
        }
        let mut help = 0;
        for player in &self.state.players {
            if player.id != controller_id && !player.has_lost {
                help = help.max(budget(&player.id)?);
            }
        }
        Ok(own + help)
    }

    /// The payment of a cast with the help of each other player. `assistable`
    /// is the generic mana of its total cost.
    pub(in crate::engine) fn assisted_payments(
        &self,
        session: &ManaDiscoverySession<'_>,
        bill: &CastManaBill<'_>,
        assistable: i32,
    ) -> Result<Vec<AssistedPayment>, EngineError> {
        let mut plans = Vec::new();
        if assistable <= 0 || !has_assist(bill.card) {
            return Ok(plans);
        }
        for (helper_index, helper) in self.state.players.iter().enumerate() {
            if helper_index == bill.player_index || helper.has_lost {
                continue;
            }
            for maximum in (1..=assistable).rev() {
                let Some(remaining) = costs_after_help(bill.mana_costs, maximum) else {
                    continue;
                };
                if self
                    .helper_payment(session, helper_index, bill.card, bill.payment_zone, maximum)?
                    .is_none()
                {
                    continue;
                }
                if let Some((payment, convoke_sources)) = session.convoke_payment_for_mana_costs(
                    bill.player_index,
                    &remaining,
                    bill.reserved,
                    Some(bill.card),
                    Some(bill.payment_zone),
                    bill.convoke_count,
                )? {
                    plans.push(AssistedPayment {
                        helper_index,
                        maximum,
                        payment,
                        convoke_sources,
                    });
                }
                break;
            }
        }
        Ok(plans)
    }

    fn helper_payment(
        &self,
        session: &ManaDiscoverySession<'_>,
        helper_index: usize,
        card: &CardDefinition,
        payment_zone: &str,
        amount: i32,
    ) -> Result<Option<ManaPayment>, EngineError> {
        Ok(session
            .convoke_payment_for_mana_costs(
                helper_index,
                &[format!("{{{amount}}}")],
                &CostReservations::new(),
                Some(card),
                Some(payment_zone),
                0,
            )?
            .map(|(payment, _)| payment))
    }

    /// `action`, cast with the help `plan` describes.
    pub(in crate::engine) fn assisted_cast(
        &self,
        action: &LegalAction,
        mana_costs: &[String],
        plan: &AssistedPayment,
    ) -> LegalAction {
        let helper = &self.state.players[plan.helper_index];
        let mut assisted = action.clone();
        assisted.id = format!("{}:assist:{}", action.id, helper.id);
        assisted.label = format!("{} with the help of {}", action.label, helper.name);
        assisted
            .decisions
            .insert(HELPER.to_string(), Value::String(helper.id.clone()));
        assisted
            .decisions
            .insert(SHARED_COSTS.to_string(), json!(mana_costs));
        assisted
            .decisions
            .insert(MAXIMUM.to_string(), Value::from(plan.maximum));
        declare_payment(&mut assisted, &plan.payment, &plan.convoke_sources);
        assisted
    }

    /// Asks the helper of an assisted cast what they pay. Returns the cast
    /// with its caster's share, and the helper's payment unless they pay
    /// nothing; `None` for a cast without help.
    pub(in crate::engine) fn settle_assist(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<(LegalAction, Option<LegalAction>)>, EngineError> {
        let Some(shared_costs) = action.decisions.get(SHARED_COSTS) else {
            return Ok(None);
        };
        let shared_costs = serde_json::from_value::<Vec<String>>(shared_costs.clone())
            .map_err(|_| EngineError::new("the assisted mana costs are malformed"))?;
        let helper_index = action
            .decisions
            .get(HELPER)
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::new("the assisted cast names no player"))
            .and_then(|helper_id| self.player_index(helper_id))?;
        let maximum = action
            .decisions
            .get(MAXIMUM)
            .and_then(integer_value)
            .unwrap_or(0);
        let caster_index = self.player_index(&action.player_id)?;
        let spell = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id));
        let source_zone = action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .unwrap_or("hand");
        let payment_zone = mana_spending_policy::cast_payment_zone(
            source_zone,
            spell.is_none_or(|spell| spell.owner == action.player_id),
        )
        .to_string();
        let session = ManaDiscoverySession::new(self);
        let helper = &self.state.players[helper_index];
        let option = |amount: i32, payment: Option<&ManaPayment>| LegalAction {
            id: format!("{}:pay:{amount}", action.id),
            kind: if payment.is_some() {
                ActionKind::ChooseResolution
            } else {
                ActionKind::DeclinePayment
            },
            player_id: helper.id.clone(),
            label: if payment.is_some() {
                format!("Help cast {}: pay {{{amount}}}", card.name)
            } else {
                "Pay nothing".to_string()
            },
            card_instance_id: action.card_instance_id.clone(),
            payment_sources: Vec::new(),
            decisions: BTreeMap::from([(AMOUNT.to_string(), Value::from(amount))]),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        };
        // Paying nothing comes first: helping is never a default.
        let mut options = vec![option(0, None)];
        for amount in 1..=maximum {
            if let Some(payment) =
                self.helper_payment(&session, helper_index, card, &payment_zone, amount)?
            {
                let mut help = option(amount, Some(&payment));
                declare_payment(&mut help, &payment, &[]);
                options.push(help);
            }
        }
        let help = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("{}:help", action.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: helper.id.clone(),
                source_card: spell.cloned(),
                source_card_instance_id: action.card_instance_id.clone(),
                choice: None,
                options,
            },
        )?;
        let amount = help
            .decisions
            .get(AMOUNT)
            .and_then(integer_value)
            .unwrap_or(0);
        let remaining = costs_after_help(&shared_costs, amount)
            .ok_or_else(|| EngineError::new("assist pays only the spell's generic mana"))?;
        let mut reserved =
            self.casting_reservations(card, &action.player_id, &action.decisions, &action.targets);
        reserved.extend(
            action
                .decisions
                .get("improviseSources")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned),
        );
        let convoke_count = action
            .decisions
            .get("convokeCount")
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let (payment, convoke_sources) = session
            .convoke_payment_for_mana_costs(
                caster_index,
                &remaining,
                &reserved,
                Some(card),
                Some(&payment_zone),
                convoke_count,
            )?
            .ok_or_else(|| {
                EngineError::new("the caster cannot pay what the assisting player left")
            })?;
        let mut settled = action.clone();
        declare_payment(&mut settled, &payment, &convoke_sources);
        Ok(Some((settled, (amount > 0).then_some(help))))
    }

    /// The helper pays their share, before the caster pays (CR 702.132a).
    pub(in crate::engine) fn pay_assist(
        &mut self,
        help: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let helper_index = self.player_index(&help.player_id)?;
        self.apply_payment(helper_index, help, Some(provider))?;
        self.record_event(
            "castAssisted",
            Some(help.player_id.clone()),
            help.card_instance_id.clone(),
            json!({ "amount": help.decisions.get(AMOUNT) }),
        );
        Ok(())
    }
}

/// `action` with the mana of `help` among the mana spent to cast it. What the
/// helper paid is already gone, so it is recorded as mana spent and never as
/// something the caster still pays.
pub(in crate::engine) fn with_assist_receipt(
    action: &LegalAction,
    help: &LegalAction,
) -> LegalAction {
    let entries = |decisions: &BTreeMap<String, Value>, key: &str| {
        decisions
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let ordered = mana_postcost_ordered::is_ordered_payment(&help.decisions);
    let mut payments = entries(&action.decisions, "manaPayment");
    let mut pool = entries(&action.decisions, "manaPoolPayment");
    pool.extend(entries(&help.decisions, "manaPoolPayment"));
    for mut entry in entries(&help.decisions, "manaPayment") {
        if value_kind(&entry) == Some("manaPaymentMetadata") {
            // Whether the caster's own payment is ordered stays its own.
            if let Some(metadata) = entry.as_object_mut() {
                metadata.remove("orderedManaPayment");
            }
            payments.push(entry);
        } else if value_kind(&entry).is_none() {
            // An ordered payment lists the mana it spends in its metadata.
            let symbols = if ordered {
                Vec::new()
            } else {
                entry["mana"].as_array().cloned().unwrap_or_default()
            };
            pool.extend(symbols.iter().map(|_| Value::Null));
            payments.push(json!({
                "kind": "manaPaymentMetadata",
                "cantBeCountered": false,
                "manaPoolSymbols": symbols,
                "sourceId": entry["sourceId"],
            }));
        }
    }
    let mut receipt = action.clone();
    receipt
        .decisions
        .insert("manaPayment".to_string(), Value::Array(payments));
    receipt
        .decisions
        .insert("manaPoolPayment".to_string(), Value::Array(pool));
    receipt
}
