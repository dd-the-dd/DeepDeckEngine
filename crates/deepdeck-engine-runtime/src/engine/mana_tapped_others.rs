//! Paying with mana abilities whose cost taps permanents their controller
//! chooses: Heritage Druid's `Tap three untapped Elves you control`,
//! Birchlore Rangers, Springleaf Drum.
//!
//! The ways to choose them are never listed. Whether a cost can be paid is
//! read from its needs (`mana_payment_flow`): a permanent makes its own mana
//! or fills one place of such a cost, once. The player is then asked which
//! ones it taps, and its answer is checked by playing it on a copy of the
//! game. Tapping them is no `{T}` ability of theirs: one that came under
//! control this turn may be chosen (CR 302.6).
use super::mana_payment_flow::{Crew, read_crewed_payment, useful_crew};
use super::mana_postcost_ordered::{
    OrderedPaymentKey, OrderedSpending, OrderedWorldCache, produced_mana_can_pay,
};
use super::mana_projection_context::ManaProjectionContext;
use super::*;

/// The cost of such an ability.
struct TapOthers<'a> {
    /// The key of each chosen permanent.
    keys: Vec<&'a str>,
    /// The declared choice they are taken from.
    choice: &'a Value,
    taps_source: bool,
}

fn taps_others(rule: &Value) -> Option<TapOthers<'_>> {
    if value_kind(rule) != Some("manaAbility")
        || !activated_rule_usable_from_zone(rule, "battlefield")
        || rule.get("activationLimit").is_some()
        || !matches!(
            rule["effects"].as_array().map(Vec::as_slice),
            Some([effect]) if value_kind(effect) == Some("addMana")
        )
    {
        return None;
    }
    let keys = chosen_tap_cost_ids(rule).collect::<Vec<_>>();
    let taps_source = rule_taps_its_source(rule);
    let costs_known = rule["costs"].as_array()?.iter().all(|cost| {
        value_kind(cost) == Some("payLife")
            || value_kind(cost) == Some("tap")
                && matches!(
                    value_kind(&cost["object"]),
                    Some("chosenTarget" | "self" | "abilitySource")
                )
    });
    let [choice] = rule["declaration"]["decisions"].as_array()?.as_slice() else {
        return None;
    };
    let id = choice["id"].as_str()?;
    let of_choice = |key: &&str| {
        **key == *id
            || key
                .strip_prefix(id)
                .is_some_and(|index| index.starts_with(':'))
    };
    (costs_known
        && !keys.is_empty()
        && keys.iter().all(of_choice)
        && value_kind(choice) == Some("chooseObjects")
        && value_kind(&choice["candidates"]) == Some("permanents")
        && choice.get("selectionConstraint").is_none()
        && integer_value(&choice["quantity"]["value"])
            .and_then(|count| usize::try_from(count).ok())
            == Some(keys.len()))
    .then_some(TapOthers {
        keys,
        choice,
        taps_source,
    })
}

/// What a payment found was asked for.
pub(super) struct PaymentBill {
    requirement: ManaRequirement,
    excluded_sources: CostReservations,
    spending_card: Option<CardDefinition>,
    ability_source: Option<CardDefinition>,
    spending_source_zone: Option<String>,
    paid: Value,
    pool_indices: Vec<usize>,
}

impl PaymentBill {
    fn spending(&self) -> OrderedSpending<'_> {
        OrderedSpending {
            excluded_sources: &self.excluded_sources,
            spending_card: self.spending_card.as_ref(),
            ability_source: self.ability_source.as_ref(),
            spending_source_zone: self.spending_source_zone.as_deref(),
        }
    }

    /// Whether this is how the mana of `action` is paid.
    pub(super) fn pays(&self, action: &LegalAction) -> bool {
        let pool = action.decisions.get("manaPoolPayment");
        action.decisions.get("manaPayment") == Some(&self.paid)
            && pool.map_or(self.pool_indices.is_empty(), |pool| {
                *pool == json!(self.pool_indices)
            })
    }
}

thread_local! {
    static BILLS: std::cell::RefCell<Option<Vec<PaymentBill>>> =
        const { std::cell::RefCell::new(None) };
}

/// The payments found while a question is answered, kept only when asked.
pub(super) struct PaymentBills;

impl PaymentBills {
    pub(super) fn during<T>(answer: impl FnOnce() -> T) -> (T, Vec<PaymentBill>) {
        let before = BILLS.with(|bills| bills.borrow_mut().replace(Vec::new()));
        let answered = answer();
        let bills = BILLS.with(|bills| std::mem::replace(&mut *bills.borrow_mut(), before));
        (answered, bills.unwrap_or_default())
    }

    pub(super) fn record(
        requirement: &ManaRequirement,
        spending: &OrderedSpending<'_>,
        payment: &ManaPayment,
    ) {
        BILLS.with(|bills| {
            if let Some(bills) = bills.borrow_mut().as_mut() {
                bills.push(PaymentBill {
                    requirement: requirement.clone(),
                    excluded_sources: spending.excluded_sources.clone(),
                    spending_card: spending.spending_card.cloned(),
                    ability_source: spending.ability_source.cloned(),
                    spending_source_zone: spending.spending_source_zone.map(ToOwned::to_owned),
                    paid: mana_payment_decision(payment),
                    pool_indices: payment.pool_indices.clone(),
                });
            }
        });
    }
}

/// An ability the player can activate for a payment, and whom it can tap.
pub(super) struct CrewOffer {
    pub(super) id: String,
    /// One way to activate it.
    pub(super) example: LegalAction,
    pub(super) taps: usize,
    pub(super) tappable: Vec<String>,
    pub(super) life: i32,
    pub(super) uncounterable: bool,
}

fn crew_action_id(source_id: &str, choice: &ManaChoice, index: usize) -> String {
    let rule = choice.native_rule_index().unwrap_or_default();
    format!("mana:{source_id}:{rule}:{index}")
}

impl GameEngine {
    /// The abilities of the player that make mana for this payment by tapping
    /// other permanents. Empty at once for a player that has none.
    fn crews(
        &self,
        player_index: usize,
        spending: &OrderedSpending<'_>,
        context: &ManaProjectionContext<'_>,
    ) -> Vec<Crew> {
        let player = &self.state.players[player_index];
        let mut crews = Vec::new();
        for source in &player.battlefield {
            let rules = source.definition.printed_rules();
            if !rules.iter().any(|rule| taps_others(rule).is_some())
                || spending.excluded_sources.contains(&source.instance_id)
            {
                continue;
            }
            let Ok(plan) =
                self.checked_mana_activation_plan_in_context(source, None, true, true, context)
            else {
                continue;
            };
            let choices = plan
                .into_activation_choices()
                .into_iter()
                .enumerate()
                .filter(|(_, choice)| {
                    !choice.symbols.is_empty()
                        && produced_mana_can_pay(
                            &choice.spend_restriction,
                            spending.spending_card,
                            spending.ability_source,
                            spending.spending_source_zone,
                        )
                })
                .collect::<Vec<_>>();
            for (index, rule) in rules.iter().enumerate() {
                let Some(cost) = taps_others(rule) else {
                    continue;
                };
                let choices = choices
                    .iter()
                    .filter(|(_, choice)| choice.native_rule_index() == Some(index))
                    .cloned()
                    .collect::<Vec<_>>();
                let among = self.tappable_for(player_index, source, &cost, spending);
                let count = cost.keys.len();
                if among.len() < count || choices.is_empty() {
                    continue;
                }
                // Everything else the activation needs is read once.
                let some = among.iter().take(count).cloned().collect::<Vec<_>>();
                let (at, choice) = &choices[0];
                if self
                    .activation_tapping(player_index, &source.instance_id, choice, *at, &some)
                    .is_none()
                {
                    continue;
                }
                crews.push(Crew {
                    source_id: source.instance_id.clone(),
                    choices,
                    count,
                    among,
                    taps_source: cost.taps_source,
                });
            }
        }
        crews
    }

    /// The untapped permanents that can be tapped for `cost`.
    fn tappable_for(
        &self,
        player_index: usize,
        source: &CardInstance,
        cost: &TapOthers<'_>,
        spending: &OrderedSpending<'_>,
    ) -> BTreeSet<String> {
        let player = &self.state.players[player_index];
        let candidates = &cost.choice["candidates"];
        let without_source =
            cost.taps_source || candidates["excludeSource"].as_bool() == Some(true);
        self.selection_candidates_with_decisions(&player.id, candidates, &BTreeMap::new(), false)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|target| match target {
                TargetRef::Permanent { instance_id } => Some(instance_id),
                _ => None,
            })
            .filter(|id| {
                !(without_source && *id == source.instance_id)
                    && !spending.excluded_sources.contains(id)
                    && player.battlefield.iter().any(|permanent| {
                        permanent.instance_id == *id
                            && permanent.controller == player.id
                            && !permanent.tapped
                    })
            })
            .collect()
    }

    /// The activation of `choice` that taps exactly `taps`, as the list of
    /// activations would give it; `None` when it is not legal.
    fn activation_tapping(
        &self,
        player_index: usize,
        source_id: &str,
        choice: &ManaChoice,
        choice_index: usize,
        taps: &[String],
    ) -> Option<LegalAction> {
        let context = ManaProjectionContext::for_value_interpretation(self);
        let declared = self
            .try_mana_activation_actions_with(
                player_index,
                &mut |source: &CardInstance| {
                    Ok::<_, EngineError>(if source.instance_id == source_id {
                        vec![choice.clone()]
                    } else {
                        Vec::new()
                    })
                },
                &mut |rule: &Value, _: &str, _: &str| {
                    let Some(cost) = taps_others(rule).filter(|cost| cost.keys.len() == taps.len())
                    else {
                        return Ok(None);
                    };
                    let targets = taps
                        .iter()
                        .map(|id| TargetRef::Permanent {
                            instance_id: id.clone(),
                        })
                        .collect::<Vec<_>>();
                    Ok(Some(vec![CastingDeclaration {
                        decisions: BTreeMap::from([(
                            cost.choice["id"].as_str().unwrap_or_default().to_string(),
                            json!(targets),
                        )]),
                        targets: cost
                            .keys
                            .iter()
                            .map(|key| (*key).to_string())
                            .zip(targets)
                            .collect(),
                        target_order: Vec::new(),
                    }]))
                },
                &mut |_, _, _, _, _| Ok(Some(ManaPayment::default())),
            )
            .ok()?;
        let mut action = self
            .refine_postcost_mana_actions(declared, &context)
            .ok()?
            .into_iter()
            .find(|action| action.decisions.get("manaProduced") == Some(&json!(choice.symbols)))?;
        action.id = format!(
            "{}={}",
            crew_action_id(source_id, choice, choice_index),
            taps.join(",")
        );
        Some(action)
    }

    /// How `requirement` is paid when the sources alone do not pay it, with
    /// the fewest permanents tapped.
    pub(super) fn payment_tapping_others(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        spending: &OrderedSpending<'_>,
        context: &ManaProjectionContext<'_>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        if spending
            .spending_card
            .is_some_and(mana_spending_policy::cast_prohibits_mana)
        {
            return Ok(None);
        }
        let _statement = action_selection_frame::NoStatement::enter();
        let crews = self.crews(player_index, spending, context);
        if crews.is_empty() {
            return Ok(None);
        }
        let requirement = self.requirement_without_forbidden_life(
            player_index,
            requirement.clone(),
            spending.spending_card,
            spending.ability_source,
        );
        let memo = context.ordered_projections_for(self);
        let key = OrderedPaymentKey::new(
            player_index,
            &requirement,
            spending.excluded_sources,
            spending.spending_card,
            spending.ability_source,
            spending.spending_source_zone,
        )?;
        if let Some(known) = memo.and_then(|memo| memo.borrow().tapping_others.get(&key).cloned()) {
            return Ok(known);
        }
        let mut worlds = OrderedWorldCache::default();
        let mut project = |prefix: &[ManaActivation]| {
            self.project_ordered_mana_prefix(
                player_index,
                prefix,
                spending.excluded_sources,
                spending.spending_card,
                spending.ability_source,
                spending.spending_source_zone,
                &mut worlds,
                memo,
            )
        };
        // Of permanents that serve alike, one that could attack is kept.
        let ready = |id: &str| {
            self.state.players[player_index]
                .battlefield
                .iter()
                .any(|permanent| permanent.instance_id == id && !permanent.summoning_sick)
        };
        let plan = project(&[])
            .ok()
            .and_then(|state| read_crewed_payment(&requirement, &state, &crews, &ready));
        let payment = plan.and_then(|plan| {
            Self::played_payment(
                &requirement,
                plan,
                &|step| {
                    let action = self.activation_tapping(
                        player_index,
                        &step.source_id,
                        &step.choice,
                        0,
                        &step.taps,
                    )?;
                    Some(ManaActivation {
                        declaration: Some(Box::new(action)),
                        source_id: step.source_id.clone(),
                        origin: step.choice.origin.clone(),
                        symbols: step.choice.symbols.clone(),
                        life_cost: step.choice.life_cost,
                        activation_requirement: ManaRequirement::default(),
                        sacrifices_source: false,
                    })
                },
                &mut project,
            )
        });
        if let Some(memo) = memo {
            memo.borrow_mut()
                .tapping_others
                .insert(key, payment.clone());
        }
        Ok(payment)
    }

    /// The most mana such abilities could make, over what each source makes:
    /// how far an X is looked for.
    pub(super) fn most_mana_tapping_others(
        &self,
        player_index: usize,
        spending_card: Option<&CardDefinition>,
        context: &ManaProjectionContext<'_>,
    ) -> usize {
        let none = CostReservations::new();
        let spending = OrderedSpending {
            excluded_sources: &none,
            spending_card,
            ability_source: None,
            spending_source_zone: None,
        };
        self.crews(player_index, &spending, context)
            .iter()
            .map(|crew| {
                let times = if crew.taps_source {
                    1
                } else {
                    crew.among.len() / crew.count
                };
                let most = crew.choices.iter().map(|(_, choice)| choice.symbols.len());
                times * most.max().unwrap_or(0)
            })
            .sum()
    }

    /// The activations of this kind that can be part of the payment `bill`
    /// asks for, each once with the permanents the player may choose.
    pub(super) fn crew_offers(&self, player_index: usize, bill: &PaymentBill) -> Vec<CrewOffer> {
        let context = ManaProjectionContext::for_value_interpretation(self);
        let spending = bill.spending();
        let crews = self.crews(player_index, &spending, &context);
        if crews.is_empty() {
            return Vec::new();
        }
        let Ok(state) = self.project_ordered_mana_prefix(
            player_index,
            &[],
            spending.excluded_sources,
            spending.spending_card,
            spending.ability_source,
            spending.spending_source_zone,
            &mut OrderedWorldCache::default(),
            None,
        ) else {
            return Vec::new();
        };
        let mut offers = Vec::new();
        for (at, crew) in crews.iter().enumerate() {
            for (index, choice) in &crew.choices {
                let tappable = useful_crew(&bill.requirement, &state, &crews, at, choice);
                if tappable.len() < crew.count {
                    continue;
                }
                let Some(example) = self.activation_tapping(
                    player_index,
                    &crew.source_id,
                    choice,
                    *index,
                    &tappable[..crew.count],
                ) else {
                    continue;
                };
                offers.push(CrewOffer {
                    id: crew_action_id(&crew.source_id, choice, *index),
                    example,
                    taps: crew.count,
                    tappable,
                    life: choice.life_cost,
                    uncounterable: choice.spend_restriction.as_ref().is_some_and(|rider| {
                        mana_retention::makes_spell_uncounterable(rider, spending.spending_card)
                    }),
                });
            }
        }
        offers
    }

    /// The activation a step names with the permanents it taps
    /// (`mana:druid:0:0=elf-1,elf-2,elf-3`); `None` for any other step, or
    /// when one of them cannot be tapped for it.
    pub(super) fn activation_named(&self, player_index: usize, step: &str) -> Option<LegalAction> {
        let (id, taps) = step.split_once('=')?;
        let taps = taps.split(',').map(ToOwned::to_owned).collect::<Vec<_>>();
        if taps.iter().collect::<BTreeSet<_>>().len() != taps.len() {
            return None;
        }
        let none = CostReservations::new();
        let spending = OrderedSpending {
            excluded_sources: &none,
            spending_card: None,
            ability_source: None,
            spending_source_zone: None,
        };
        let player = &self.state.players[player_index];
        let source = player
            .battlefield
            .iter()
            .find(|permanent| id.starts_with(&format!("mana:{}:", permanent.instance_id)))?;
        let context = ManaProjectionContext::for_value_interpretation(self);
        let (index, choice) = self
            .checked_mana_activation_plan_in_context(source, None, true, true, &context)
            .ok()?
            .into_activation_choices()
            .into_iter()
            .enumerate()
            .find(|(index, choice)| crew_action_id(&source.instance_id, choice, *index) == id)?;
        let cost = taps_others(choice.program(source)?)?;
        let among = self.tappable_for(player_index, source, &cost, &spending);
        if !taps.iter().all(|id| among.contains(id)) {
            return None;
        }
        self.activation_tapping(player_index, &source.instance_id, &choice, index, &taps)
    }
}

/// The permanents an activation taps for its cost, its source aside. No other
/// mana ability offered for a payment names an object.
pub(super) fn tapped_others(activation: &LegalAction) -> Vec<String> {
    let mut taps = activation.targets.iter().collect::<Vec<_>>();
    taps.sort_by_key(|(key, _)| (key.len(), (*key).clone()));
    taps.into_iter()
        .filter_map(|(_, target)| match target {
            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
            _ => None,
        })
        .collect()
}

/// Whether every mana ability of this permanent taps others for its cost:
/// its activations are not worth listing one by one.
pub(super) fn only_taps_others(permanent: &CardInstance) -> bool {
    let rules = permanent.definition.printed_rules();
    let mut makers = rules
        .iter()
        .filter(|rule| value_kind(rule) == Some("manaAbility"))
        .peekable();
    makers.peek().is_some() && makers.all(|rule| taps_others(rule).is_some())
}
