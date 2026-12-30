//! How a player told its playable cards pays for the action it chose: asked
//! only when it matters, and answered by naming the mana abilities to
//! activate, one at a time.
//!
//! Each step is made on a copy of the game, by the rules of any mana ability:
//! what is left to pay is what the generators still pay from sources there.
//! Nothing happens to the game before the payment is whole, so taking a step
//! back is free. The action then offered pays with an ordered payment: those
//! abilities in that order, then the mana they made.

use super::super::*;

/// Mana abilities one payment activates at most.
const MAX_PAYMENT_STEPS: usize = 64;

/// A copy of the game after `steps`, and the action as it is paid there.
struct PaymentWorld {
    engine: GameEngine,
    steps: Vec<LegalAction>,
    action: LegalAction,
}

/// What activating a source does besides its mana's colors.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct SideEffects {
    life: i32,
    permanents: usize,
    tapped: usize,
    mana: Vec<String>,
    /// The spell its mana pays cannot be countered.
    uncounterable: bool,
}

/// Which of its mana payment's units `action` takes from the `floating` ones
/// already in the pool: an ordered payment also lists the mana it makes.
fn pool_units(action: &LegalAction, floating: usize) -> Vec<bool> {
    action
        .decisions
        .get("manaPoolPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|unit| {
            unit.as_u64()
                .and_then(|unit| usize::try_from(unit).ok())
                .is_some_and(|unit| unit < floating)
        })
        .collect()
}

fn pool_spent(action: &LegalAction, floating: usize) -> usize {
    pool_units(action, floating)
        .into_iter()
        .filter(|floated| *floated)
        .count()
}

/// The life `action` pays in place of Phyrexian mana.
fn phyrexian_life(action: &LegalAction) -> i64 {
    payment_entries(action)
        .filter(|entry| value_kind(entry) == Some("phyrexianManaPayment"))
        .filter_map(|entry| entry["lifePaid"].as_i64())
        .sum()
}

fn payment_entries(action: &LegalAction) -> impl Iterator<Item = &Value> {
    action
        .decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn pool_symbols(action: &LegalAction, floating: usize) -> Vec<String> {
    payment_entries(action)
        .filter(|entry| value_kind(entry) == Some("manaPaymentMetadata"))
        .flat_map(|entry| entry["manaPoolSymbols"].as_array().into_iter().flatten())
        .zip(pool_units(action, floating))
        .filter(|(_, floated)| *floated)
        .filter_map(|(symbol, _)| symbol.as_str())
        .map(str::to_string)
        .collect()
}

/// What is left of `cost` once `paid` is spent on it: on a symbol of that mana
/// first, then on one that also takes something else, then on generic mana, so
/// that what is left is the easiest to pay. `None` when nothing is paid, or
/// when a unit pays a symbol it does not match.
pub(in crate::engine) fn cost_left(cost: &str, paid: &[String]) -> Option<String> {
    let mut symbols = cost
        .split(['{', '}'])
        .filter(|symbol| !symbol.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    for unit in paid {
        let exact = symbols.iter().position(|symbol| symbol == unit);
        let flexible = || {
            symbols
                .iter()
                .position(|symbol| symbol.split('/').any(|part| part == unit))
        };
        if let Some(index) = exact.or_else(flexible) {
            symbols.remove(index);
            continue;
        }
        let (index, generic) = symbols.iter().enumerate().find_map(|(index, symbol)| {
            let generic = symbol.parse::<u64>().ok().filter(|count| *count > 0)?;
            Some((index, generic))
        })?;
        symbols[index] = (generic - 1).to_string();
    }
    symbols.retain(|symbol| symbol != "0");
    (!paid.is_empty() && !symbols.is_empty()).then(|| {
        symbols
            .iter()
            .map(|symbol| format!("{{{symbol}}}"))
            .collect()
    })
}

/// Everything `action` states but how its mana is paid.
fn statement(action: &LegalAction) -> ActionSelection {
    ActionSelection {
        decisions: action
            .decisions
            .iter()
            .filter(|(id, _)| {
                !matches!(id.as_str(), "manaPayment" | "manaPoolPayment")
                    && !id.starts_with("__deepdeck")
            })
            .map(|(id, value)| (id.clone(), value.clone()))
            .collect(),
        targets: action.targets.clone(),
        ..ActionSelection::default()
    }
}

impl GameEngine {
    /// Where the payment of `action` stands after the mana abilities `steps`
    /// names, or `None` when one of them cannot be activated or leaves the
    /// action unpayable.
    pub(in crate::engine) fn payment_choice(
        &self,
        player_index: usize,
        action: &LegalAction,
        steps: &[String],
    ) -> Result<Option<OpenPayment>, EngineError> {
        let Some(world) = self.payment_world(player_index, action, steps)? else {
            return Ok(None);
        };
        let offered = world.engine.useful_activations(player_index, &world)?;
        let crews = world.engine.useful_crews(player_index, &world)?;
        let nothing_offered = offered.is_empty() && crews.is_empty();
        let complete = world.action.payment_sources.is_empty()
            && (phyrexian_life(&world.action) == 0 || nothing_offered);
        // Once the player pays by hand, the question is asked.
        let matters = steps.is_empty()
            && !complete
            && !nothing_offered
            && world
                .engine
                .payment_matters(player_index, &world, &offered, &crews)?;
        let cost = self.offered_cast_cost(action);
        let paid = pool_symbols(
            &world.action,
            world.engine.state.players[player_index].mana_pool.len(),
        );
        Ok(Some(OpenPayment {
            action_id: action.id.clone(),
            cost_left: cost.as_deref().and_then(|cost| cost_left(cost, &paid)),
            cost,
            paid,
            steps: world.steps.iter().map(payment_source).collect(),
            sources: offered
                .iter()
                .map(|(activation, effects)| PaymentSource {
                    life: i64::from(effects.life),
                    sacrificed: effects.permanents,
                    uncounterable: effects.uncounterable,
                    ..payment_source(activation)
                })
                .chain(crews.into_iter().map(|crew| PaymentSource {
                    action_id: crew.id,
                    life: i64::from(crew.life),
                    uncounterable: crew.uncounterable,
                    taps: crew.taps,
                    tappable: crew.tappable,
                    tapped: Vec::new(),
                    ..payment_source(&crew.example)
                }))
                .collect(),
            automatic: world.action.payment_sources.clone(),
            automatic_steps: automatic_steps(&world.action),
            life: phyrexian_life(&world.action),
            complete,
            matters,
        }))
    }

    /// `action` paid by the mana abilities `steps` names, then by the ones
    /// its automatic payment still needs.
    pub(in crate::engine) fn paid_by_hand(
        &self,
        player_index: usize,
        action: &LegalAction,
        steps: &[String],
    ) -> Result<Option<LegalAction>, EngineError> {
        if steps.is_empty() {
            return Ok(Some(action.clone()));
        }
        let Some(mut world) = self.payment_world(player_index, action, steps)? else {
            return Ok(None);
        };
        // The sources left are activated as the player's own are.
        while let Some(source) = world.action.payment_sources.first().cloned() {
            if world.steps.len() >= MAX_PAYMENT_STEPS {
                return Ok(None);
            }
            let wanted = payment_entries(&world.action)
                .find(|entry| entry["sourceId"].as_str() == Some(source.as_str()))
                .cloned()
                .unwrap_or_default();
            // What it taps for its cost is already chosen.
            if let Some(declared) = declared_activation(&wanted)
                && !declared.targets.is_empty()
            {
                if !world.activate(player_index, &declared)? {
                    return Ok(None);
                }
                continue;
            }
            let activations = world.engine.activations_of(player_index, &source)?;
            let same = |activation: &&LegalAction| {
                activation.decisions.get("manaProduced") == wanted.get("mana")
                    && activation
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        == wanted["ruleIndex"].as_u64()
            };
            let Some(activation) = activations.iter().find(same) else {
                return Ok(None);
            };
            if !world.activate(player_index, activation)? {
                return Ok(None);
            }
        }
        let PaymentWorld {
            engine: _,
            steps,
            action: paid,
        } = world;
        let payment = ManaPayment {
            ordered: true,
            activations: steps
                .iter()
                .map(|step| {
                    Ok(ManaActivation {
                        declaration: Some(Box::new(step.clone())),
                        source_id: step.card_instance_id.clone().unwrap_or_default(),
                        origin: granted_mana_program::declared_origin(step)?,
                        symbols: step
                            .decisions
                            .get("manaProduced")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                        life_cost: step
                            .decisions
                            .get("lifePaid")
                            .and_then(Value::as_i64)
                            .and_then(|life| i32::try_from(life).ok())
                            .unwrap_or(0),
                        activation_requirement: ManaRequirement::default(),
                        sacrifices_source: false,
                    })
                })
                .collect::<Result<Vec<_>, EngineError>>()?,
            ..ManaPayment::default()
        };
        let mut receipts = mana_payment_decision(&payment)
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| value_kind(entry).is_none())
            .cloned()
            .collect::<Vec<_>>();
        let mut metadata = json!({
            "kind": "manaPaymentMetadata",
            "cantBeCountered": false,
            "manaPoolSymbols": [],
        });
        for entry in payment_entries(&paid) {
            if value_kind(entry) == Some("manaPaymentMetadata") {
                metadata = entry.clone();
            } else {
                receipts.push(entry.clone());
            }
        }
        metadata["orderedManaPayment"] = Value::Bool(true);
        receipts.push(metadata);
        let mut paid = paid;
        paid.id.clone_from(&action.id);
        paid.payment_sources = payment
            .activations
            .iter()
            .map(|activation| activation.source_id.clone())
            .collect();
        paid.decisions
            .insert("manaPayment".to_string(), Value::Array(receipts));
        Ok(Some(paid))
    }

    fn payment_world(
        &self,
        player_index: usize,
        action: &LegalAction,
        steps: &[String],
    ) -> Result<Option<PaymentWorld>, EngineError> {
        if steps.len() > MAX_PAYMENT_STEPS {
            return Ok(None);
        }
        let mut world = PaymentWorld {
            engine: self.clone(),
            steps: Vec::new(),
            action: action.clone(),
        };
        for step in steps {
            if step.contains('=') {
                let Some(activation) = world.engine.activation_named(player_index, step) else {
                    return Ok(None);
                };
                if !world.activate(player_index, &activation)? {
                    return Ok(None);
                }
                continue;
            }
            // The id names the source: only its abilities are read.
            let source = world.engine.state.players[player_index]
                .battlefield
                .iter()
                .find(|permanent| step.starts_with(&format!("mana:{}:", permanent.instance_id)))
                .map(|permanent| permanent.instance_id.clone());
            let Some(source) = source else {
                return Ok(None);
            };
            let activations = world.engine.activations_of(player_index, &source)?;
            let Some(activation) = activations.iter().find(|activation| activation.id == *step)
            else {
                return Ok(None);
            };
            if !world.activate(player_index, activation)? {
                return Ok(None);
            }
        }
        Ok(Some(world))
    }

    /// The mana abilities of `source` that take no other source to activate:
    /// the player activates that one first.
    fn activations_of(
        &self,
        player_index: usize,
        source: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        let mut activations =
            self.discovered_actions_of_source(&self.discovery(), player_index, source)?;
        activations.retain(|action| {
            action_selection_frame::is_mana_ability(action) && action.payment_sources.is_empty()
        });
        Ok(activations)
    }

    /// The action `selection` states, paid here.
    fn paid_here(
        &self,
        player_index: usize,
        source: &str,
        selection: &ActionSelection,
    ) -> Result<Option<LegalAction>, EngineError> {
        Ok(self
            .discovered_actions_agreeing(&self.discovery(), player_index, source, selection, true)?
            .pop())
    }

    /// The abilities that tap permanents of the player's choice whose mana the
    /// action could spend. Whom they tap is asked, never listed.
    fn useful_crews(
        &self,
        player_index: usize,
        world: &PaymentWorld,
    ) -> Result<Vec<mana_tapped_others::CrewOffer>, EngineError> {
        let Some(source) = world.action.card_instance_id.as_deref() else {
            return Ok(Vec::new());
        };
        if world.action.payment_sources.is_empty() && phyrexian_life(&world.action) == 0 {
            return Ok(Vec::new());
        }
        // The cost is read where the payment of the action is made.
        let (paid, bills) = mana_tapped_others::PaymentBills::during(|| {
            self.paid_here(player_index, source, &statement(&world.action))
        });
        let Some(paid) = paid? else {
            return Ok(Vec::new());
        };
        let bill = bills.iter().rev().find(|bill| bill.pays(&paid));
        Ok(bill.map_or_else(Vec::new, |bill| self.crew_offers(player_index, bill)))
    }

    /// The activations whose mana the action would spend, with what they do.
    /// Of interchangeable permanents, each is listed but one is tried. An
    /// ability that taps others is in `useful_crews`, one paid with other
    /// objects is the player's to activate first, and of the ways one permanent
    /// makes the last mana, alike but for its color, only the first is listed.
    fn useful_activations(
        &self,
        player_index: usize,
        world: &PaymentWorld,
    ) -> Result<Vec<(LegalAction, SideEffects)>, EngineError> {
        let Some(source) = world.action.card_instance_id.as_deref() else {
            return Ok(Vec::new());
        };
        if world.action.payment_sources.is_empty() && phyrexian_life(&world.action) == 0 {
            return Ok(Vec::new());
        }
        let selection = statement(&world.action);
        let floating = |engine: &Self| engine.state.players[player_index].mana_pool.len();
        let spent = pool_spent(&world.action, floating(self));
        let spell = (world.action.kind == ActionKind::CastSpell)
            .then(|| self.offered_casting_definition(&world.action))
            .flatten()
            .map(|(_, definition)| definition);
        let twins = self.payment_twins(player_index);
        let mut tried = BTreeMap::<(String, String), Option<(SideEffects, bool)>>::new();
        let mut useful = Vec::new();
        for permanent in &self.state.players[player_index].battlefield {
            if mana_tapped_others::only_taps_others(permanent) {
                continue;
            }
            let id = permanent.instance_id.as_str();
            let mut last_mana = Vec::new();
            for activation in self.activations_of(player_index, id)? {
                if !activation.targets.is_empty() {
                    continue;
                }
                let way = activation.id.replacen(id, "", 1);
                let key = (twins[id].clone(), way);
                let effects = match tried.get(&key) {
                    Some(effects) => effects.clone(),
                    None => {
                        let effects =
                            self.after_activation(player_index, &activation)
                                .and_then(|next| {
                                    let paid = next
                                        .paid_here(player_index, source, &selection)
                                        .ok()
                                        .flatten()?;
                                    (pool_spent(&paid, floating(&next)) > spent).then(|| {
                                        let last = paid.payment_sources.is_empty()
                                            && phyrexian_life(&paid) == 0
                                            && payment_source(&activation).mana.len() == 1;
                                        (
                                            self.side_effects(player_index, &next, spell.as_ref()),
                                            last,
                                        )
                                    })
                                });
                        tried.insert(key, effects.clone());
                        effects
                    }
                };
                let Some((effects, last)) = effects else {
                    continue;
                };
                if last {
                    if last_mana.contains(&effects) {
                        continue;
                    }
                    last_mana.push(effects.clone());
                }
                useful.push((activation, effects));
            }
        }
        Ok(useful)
    }

    /// The game once `activation` resolved; `None` when it asks something
    /// else on the way, so that only the player itself can activate it.
    fn after_activation(&self, player_index: usize, activation: &LegalAction) -> Option<Self> {
        let mut next = self.clone();
        next.apply_mana_ability_action(
            player_index,
            activation,
            &mut mana_postcost_preview::UndeclaredPreviewChoice::default(),
        )
        .ok()?;
        Some(next)
    }

    fn side_effects(
        &self,
        player_index: usize,
        next: &Self,
        spell: Option<&CardDefinition>,
    ) -> SideEffects {
        let (before, after) = (
            &self.state.players[player_index],
            &next.state.players[player_index],
        );
        let tapped = |player: &EnginePlayer| {
            player
                .battlefield
                .iter()
                .filter(|permanent| permanent.tapped)
                .count()
        };
        let mut mana = after
            .mana_pool
            .iter()
            .skip(before.mana_pool.len())
            .map(|unit| json!(unit.spend_restriction).to_string())
            .collect::<Vec<_>>();
        mana.sort();
        let uncounterable = spell.is_some()
            && after
                .mana_pool
                .iter()
                .skip(before.mana_pool.len())
                .filter_map(|unit| unit.spend_restriction.as_ref())
                .any(|rider| mana_retention::makes_spell_uncounterable(rider, spell));
        SideEffects {
            life: before.life - after.life,
            permanents: before
                .battlefield
                .len()
                .saturating_sub(after.battlefield.len()),
            tapped: tapped(after).saturating_sub(tapped(before)),
            mana,
            uncounterable,
        }
    }

    /// For each permanent of the player, the first one it is interchangeable
    /// with, or itself. A land that is no creature is never summoning sick,
    /// and two printings of a card are the same card.
    fn payment_twins(&self, player_index: usize) -> BTreeMap<String, String> {
        let mut player = self.state.players[player_index].clone();
        for permanent in &mut player.battlefield {
            permanent.definition.id = String::new();
            if let Some(printed) = &mut permanent.printed_definition {
                printed.id = String::new();
            }
            if !self.permanent_is_creature(permanent) {
                permanent.summoning_sick = false;
            }
        }
        let plans = player
            .battlefield
            .iter()
            .map(|permanent| {
                (
                    permanent.instance_id.to_string(),
                    self.mana_choices_for_permanent(permanent, None, true, true),
                )
            })
            .collect();
        let classes = self.interchangeable_permanents(&player, &plans);
        player
            .battlefield
            .iter()
            .map(|permanent| {
                let id = permanent.instance_id.to_string();
                let first = classes.get(&id).map_or_else(
                    || id.clone(),
                    |first| player.battlefield[*first].instance_id.to_string(),
                );
                (id, first)
            })
            .collect()
    }

    /// Whether another payment than the automatic one leaves the player
    /// something else: other sources untapped (interchangeable ones aside),
    /// or another life total, sacrifice or rider. Two payments without a
    /// needless source differ in the sources they use only if one of them can
    /// do with fewer of some kind the other uses.
    fn payment_matters(
        &self,
        player_index: usize,
        world: &PaymentWorld,
        offered: &[(LegalAction, SideEffects)],
        crews: &[mana_tapped_others::CrewOffer],
    ) -> Result<bool, EngineError> {
        // Whom to tap, when more than needed can be.
        let steps = automatic_steps(&world.action);
        if !steps.is_empty() && crews.iter().any(|crew| crew.tappable.len() > crew.taps) {
            return Ok(true);
        }
        // Paying life where a source could pay instead.
        if phyrexian_life(&world.action) > 0 {
            return Ok(true);
        }
        let Some(source) = world.action.card_instance_id.as_deref() else {
            return Ok(false);
        };
        let twins = self.payment_twins(player_index);
        let mut used = BTreeMap::<&str, usize>::new();
        for source in &world.action.payment_sources {
            // Another player assists: its sources are its own.
            let Some(kind) = twins.get(source) else {
                continue;
            };
            *used.entry(kind.as_str()).or_default() += 1;
            let mut effects = offered
                .iter()
                .filter(|(activation, _)| {
                    activation.card_instance_id.as_deref() == Some(source.as_str())
                })
                .map(|(_, effects)| effects);
            let first = effects.next();
            if effects.any(|other| Some(other) != first) {
                return Ok(true);
            }
        }
        if offered.is_empty() {
            return Ok(false);
        }
        if offered
            .iter()
            .filter_map(|(activation, _)| twins.get(activation.card_instance_id.as_deref()?))
            .all(|kind| used.len() == 1 && used.contains_key(kind.as_str()))
        {
            return Ok(false);
        }
        let selection = statement(&world.action);
        for (kind, count) in used {
            let mut fewer = self.clone();
            let mut left = count - 1;
            for permanent in &mut fewer.state.players[player_index].battlefield {
                if permanent.tapped
                    || twins
                        .get(&*permanent.instance_id)
                        .is_none_or(|own| own.as_str() != kind)
                {
                    continue;
                }
                if left > 0 {
                    left -= 1;
                } else {
                    permanent.tapped = true;
                }
            }
            if fewer.paid_here(player_index, source, &selection)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl PaymentWorld {
    /// Activates `activation` here, if the action can still be paid after it.
    fn activate(
        &mut self,
        player_index: usize,
        activation: &LegalAction,
    ) -> Result<bool, EngineError> {
        let Some(source) = self.action.card_instance_id.clone() else {
            return Ok(false);
        };
        let Some(next) = self.engine.after_activation(player_index, activation) else {
            return Ok(false);
        };
        let Some(action) = next.paid_here(player_index, &source, &statement(&self.action))? else {
            return Ok(false);
        };
        self.engine = next;
        self.steps.push(activation.clone());
        self.action = action;
        Ok(true)
    }
}

fn payment_source(activation: &LegalAction) -> PaymentSource {
    PaymentSource {
        action_id: activation.id.clone(),
        card_instance_id: activation.card_instance_id.clone().unwrap_or_default(),
        label: activation.label.clone(),
        mana: activation
            .decisions
            .get("manaProduced")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        life: 0,
        sacrificed: 0,
        uncounterable: false,
        taps: 0,
        tappable: Vec::new(),
        tapped: mana_tapped_others::tapped_others(activation),
    }
}

/// The activation a payment entry was made with.
fn declared_activation(entry: &Value) -> Option<LegalAction> {
    serde_json::from_value(entry.get("activationDeclaration")?.clone()).ok()
}

/// The activations of the automatic payment, when one of them taps others:
/// the permanents that pay are then not all sources.
fn automatic_steps(action: &LegalAction) -> Vec<PaymentSource> {
    let steps = payment_entries(action)
        .filter_map(declared_activation)
        .map(|activation| payment_source(&activation))
        .collect::<Vec<_>>();
    if steps.iter().all(|step| step.tapped.is_empty()) {
        return Vec::new();
    }
    steps
}
