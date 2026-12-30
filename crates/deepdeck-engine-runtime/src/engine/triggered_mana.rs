//! Triggered mana abilities (CR 605.1b): `Whenever you tap a creature for
//! mana, add an additional {G}`, `Whenever a player taps a land for mana,
//! that player adds one mana of any type that land produced`.
//!
//! One never uses the stack: it resolves at once after the mana ability that
//! triggered it (CR 605.4a), so its mana pays the very cost that ability was
//! activated for. The planner of the tapped permanent counts it in each output
//! (`ManaChoice::triggered`, the tail of `symbols`), the activation adds it, and
//! the trigger publication leaves it out. What else it does (`and this
//! enchantment deals 1 damage to the player`) follows its mana, at once too.
//!
//! What this module does not resolve at once stays an ordinary trigger: one
//! that adds no mana, adds it to another player than the tapping one, or has a
//! limit.
use super::mana_projection_context::ExecutableManaOutputs;
use super::*;

/// One triggered mana ability of a tapped permanent's mana ability.
struct TriggeredMana {
    observer: CardInstance,
    rule: Value,
    /// How many times it triggers: none when its condition is not met.
    times: usize,
    /// The outputs it may add, for all the times it triggers.
    options: Vec<Vec<String>>,
}

/// The attributes this module does not evaluate.
const UNREAD: [&str; 4] = [
    "eventCondition",
    "declaration",
    "triggerLimit",
    "minimumClassLevel",
];

fn is_mana_effect(effect: &Value) -> bool {
    value_kind(effect) == Some("addMana")
        && effect.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| matches!(key.as_str(), "kind" | "performer" | "player" | "mana"))
        })
}

/// Whether the rule adds mana, by effects this module reads.
fn adds_mana(rule: &Value) -> bool {
    UNREAD.iter().all(|key| rule.get(key).is_none())
        && rule["event"]["firstTimeEachTurn"].as_bool() != Some(true)
        && rule["effects"].as_array().is_some_and(|effects| {
            effects.iter().any(is_mana_effect)
                && effects
                    .iter()
                    .all(|effect| is_mana_effect(effect) || !rule_contains_kind(effect, "addMana"))
        })
}

fn observes_tapping_for_mana(rule: &Value) -> bool {
    triggered_event_variants(&rule["event"])
        .iter()
        .any(|event| value_kind(event) == Some("controlledPermanentManaAbilityActivated"))
}

/// Whether an `addMana` of `observer` performs for the player who tapped.
fn performs_for_tapper(player: &Value, observer: &CardInstance, tapper: &str) -> bool {
    match value_kind(player) {
        Some("abilityController") => observer.controller == tapper,
        Some("triggeringPlayer") => true,
        Some("controllerOf") => match value_kind(&player["object"]) {
            Some("self" | "abilitySource") => observer.controller == tapper,
            Some("triggeringPermanent") => true,
            _ => false,
        },
        _ => false,
    }
}

impl ManaChoice {
    /// What the mana ability itself produces, without its triggers.
    pub(super) fn own_symbols(&self) -> &[String] {
        &self.symbols[..self.symbols.len().saturating_sub(self.triggered.len())]
    }

    /// This choice with `more` added by triggered mana abilities.
    pub(super) fn with_triggered(&self, more: &[String]) -> Self {
        let mut choice = self.clone();
        choice.symbols.extend(more.iter().cloned());
        choice.triggered.extend(more.iter().cloned());
        choice
    }
}

impl GameEngine {
    /// Whether a triggered mana ability may add to what a permanent makes.
    /// Its unspent mana stays in the pool, which only the ordered payment keeps.
    pub(super) fn has_triggered_mana_abilities(&self) -> bool {
        let adds = |rule: &Value| observes_tapping_for_mana(rule) && adds_mana(rule);
        self.state
            .players
            .iter()
            .flat_map(|player| &player.battlefield)
            .any(|permanent| permanent.definition.printed_rules().iter().any(adds))
            || self
                .lasting_created_triggers()
                .iter()
                .any(|(_, rule)| adds(rule))
            || self.state.players.iter().any(|player| {
                let printed =
                    |card: &CardInstance| card.definition.printed_rules().iter().any(adds);
                player.command_zone.iter().any(printed)
                    || player.graveyard.iter().chain(&player.exile).any(|card| {
                        let zoned = |rule: &Value| rule.get("triggerZone").is_some() && adds(rule);
                        card.definition.printed_rules().iter().any(zoned)
                    })
            })
    }

    fn mana_trigger_decisions(
        mana_source: &CardInstance,
        produced: &[String],
    ) -> BTreeMap<String, Value> {
        BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                json!(mana_source.instance_id),
            ),
            (
                "triggeringPermanentController".to_string(),
                json!(mana_source.controller),
            ),
            (
                "triggeringPlayerId".to_string(),
                json!(mana_source.controller),
            ),
            ("manaProduced".to_string(), json!(produced)),
        ])
    }

    /// The triggered mana abilities that see `mana_source` tapped for `produced`.
    fn triggered_mana_of(
        &self,
        mana_source: &CardInstance,
        produced: &[String],
    ) -> Vec<TriggeredMana> {
        let mut observers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| &player.battlefield)
            .filter_map(|source| {
                let rules = self
                    .effective_rules(source)
                    .iter()
                    .filter(|rule| {
                        observes_tapping_for_mana(rule) && self.rule_active_for_source(source, rule)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                (!rules.is_empty()).then(|| (source.clone(), rules, false))
            })
            .collect::<Vec<_>>();
        observers.extend(
            self.card_zone_observer_rules()
                .into_iter()
                .map(|(source, rules)| (source, rules, false)),
        );
        observers.extend(
            self.lasting_created_triggers()
                .into_iter()
                .map(|(source, rule)| (source, vec![rule], true)),
        );
        let mut found = Vec::new();
        for (observer, rules, created) in observers {
            for rule in rules {
                if adds_mana(&rule)
                    && triggered_rule_supported(&rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some("controlledPermanentManaAbilityActivated")
                                && self.tapped_for_mana_observed(event, &observer, mana_source)
                        })
                    && let Some((times, options)) = self.triggered_mana_options(
                        &observer,
                        &rule,
                        created,
                        mana_source,
                        produced,
                    )
                {
                    found.push(TriggeredMana {
                        observer: observer.clone(),
                        rule,
                        times,
                        options,
                    });
                }
            }
        }
        found
    }

    /// The times it triggers and what it may add; `None` when the ability is
    /// not one that resolves at once here.
    fn triggered_mana_options(
        &self,
        observer: &CardInstance,
        rule: &Value,
        created: bool,
        mana_source: &CardInstance,
        produced: &[String],
    ) -> Option<(usize, Vec<Vec<String>>)> {
        let tapper = &mana_source.controller;
        let mut decisions = Self::mana_trigger_decisions(mana_source, produced);
        Self::merge_created_trigger_decisions(rule, &mut decisions);
        let pending = self.pending_trigger(observer, &decisions, Some(rule));
        // CR 603.4: with its `if` not met it adds nothing.
        if rule
            .get("condition")
            .is_some_and(|condition| !self.pending_trigger_condition_holds(condition, &pending))
        {
            return Some((0, vec![Vec::new()]));
        }
        // CR 603.2d: an ability may trigger an additional time; a created
        // trigger is no ability of a permanent.
        let times = if created {
            1
        } else {
            1 + usize::try_from(
                self.additional_trigger_count(observer, rule, &decisions)
                    .ok()?,
            )
            .ok()?
        };
        let mut combined = vec![Vec::new()];
        for _ in 0..times {
            let effects = rule["effects"].as_array().into_iter().flatten();
            for effect in effects.filter(|effect| is_mana_effect(effect)) {
                // `that player adds …`: the performer, before the ability's player.
                let adds = effect.get("performer").unwrap_or(&effect["player"]);
                if !performs_for_tapper(adds, observer, tapper) {
                    return None;
                }
                let options = match self
                    .try_runtime_mana_options(
                        &effect["mana"],
                        tapper,
                        &pending,
                        &BTreeMap::new(),
                        &decisions,
                    )
                    .ok()?
                {
                    ExecutableManaOutputs::NoMana(_) => continue,
                    ExecutableManaOutputs::Choices(options) => options,
                };
                combined = with_each(&combined, &options);
            }
        }
        Some((times, combined))
    }

    /// `choices` of `permanent` with the mana their triggers add.
    pub(super) fn with_triggered_mana(
        &self,
        permanent: &CardInstance,
        choices: Vec<ManaChoice>,
    ) -> Vec<ManaChoice> {
        if !self.has_triggered_mana_abilities() {
            return choices;
        }
        choices
            .into_iter()
            .flat_map(|choice| {
                // CR 106.12a: tapped for mana, by a {T} cost, and some made.
                let tapped = choice
                    .program(permanent)
                    .is_none_or(|rule| rule_taps_its_source(rule));
                if !tapped || choice.symbols.is_empty() {
                    return vec![choice];
                }
                self.triggered_mana_of(permanent, choice.own_symbols())
                    .iter()
                    .fold(vec![Vec::new()], |added, trigger| {
                        with_each(&added, &trigger.options)
                    })
                    .into_iter()
                    .map(|triggered| choice.with_triggered(&triggered))
                    .collect()
            })
            .collect()
    }

    /// The abilities the activation already resolved, which the trigger
    /// publication leaves out: each observer's id with its rule.
    pub(super) fn mana_triggers_resolved_at_once(
        &self,
        mana_source: &CardInstance,
        produced: &[String],
    ) -> Vec<(String, Value)> {
        if !self.has_triggered_mana_abilities() {
            return Vec::new();
        }
        self.triggered_mana_of(mana_source, produced)
            .into_iter()
            .map(|trigger| (trigger.observer.instance_id, trigger.rule))
            .collect()
    }

    /// What the triggered mana abilities of a permanent tapped for mana do
    /// besides adding theirs (CR 605.4a).
    pub(super) fn finish_triggered_mana_abilities(
        &mut self,
        mana_source: &CardInstance,
        produced: &[String],
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if produced.is_empty() || !self.has_triggered_mana_abilities() {
            return Ok(());
        }
        for trigger in self.triggered_mana_of(mana_source, produced) {
            let effects = trigger.rule["effects"].as_array().into_iter().flatten();
            let others = effects
                .filter(|effect| !is_mana_effect(effect))
                .cloned()
                .collect::<Vec<_>>();
            if others.is_empty() {
                continue;
            }
            let mut decisions = Self::mana_trigger_decisions(mana_source, produced);
            Self::merge_created_trigger_decisions(&trigger.rule, &mut decisions);
            let pending = self.pending_trigger(&trigger.observer, &decisions, Some(&trigger.rule));
            let others = Value::Array(others);
            for _ in 0..trigger.times {
                let mut bindings = self.captured_reference_bindings(&pending);
                let mut decisions = pending.decisions.clone();
                self.execute_effects(&others, &pending, &mut bindings, &mut decisions, provider)?;
            }
        }
        Ok(())
    }
}

/// Every output of `combined` followed by every one of `options`, once each.
fn with_each(combined: &[Vec<String>], options: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut seen = BTreeSet::new();
    combined
        .iter()
        .flat_map(|base| {
            options.iter().map(move |more| {
                let mut both = [base.as_slice(), more].concat();
                both.sort();
                both
            })
        })
        .filter(|both| seen.insert(both.clone()))
        .collect()
}
