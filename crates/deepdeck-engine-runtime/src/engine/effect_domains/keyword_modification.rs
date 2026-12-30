//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::*;

thread_local! {
    /// Set while a granted changeling is being evaluated: a nested
    /// creature-type read inside that evaluation sees printed changeling only.
    static EVALUATING_GRANTED_CHANGELING: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Clears the reentrancy flag even if the evaluation unwinds.
struct GrantedChangelingScope;

impl GrantedChangelingScope {
    fn enter() -> Option<Self> {
        EVALUATING_GRANTED_CHANGELING.with(|flag| {
            if flag.get() {
                None
            } else {
                flag.set(true);
                Some(Self)
            }
        })
    }
}

impl Drop for GrantedChangelingScope {
    fn drop(&mut self) {
        EVALUATING_GRANTED_CHANGELING.with(|flag| flag.set(false));
    }
}

impl GameEngine {
    /// Whether the permanent is every creature type through changeling
    /// (CR 702.73a). Printed changeling is a characteristic-defining ability
    /// applied in layer 4 before any ability loss (CR 604.3, 613.1d, 613.3).
    /// A granted changeling (a static grant, a resolved grant or a counter)
    /// is read through the effective keyword. That read evaluates static
    /// selectors and conditions which may themselves ask for creature types,
    /// so while it runs a nested changeling read sees printed changeling
    /// only: the type layer never depends on itself.
    pub(in crate::engine) fn permanent_has_changeling(&self, permanent: &CardInstance) -> bool {
        if permanent_printed_has_keyword(permanent, "changeling") {
            return true;
        }
        let Some(_scope) = GrantedChangelingScope::enter() else {
            return false;
        };
        self.permanent_has_effective_keyword(permanent, "changeling")
    }
}

/// A keyword a resolved effect removed for as long as the object stays on
/// the battlefield (`it loses defender`). The marker lives on the object, so
/// a zone change ends it (CR 400.7); it is not a copiable value (CR 707.2).
pub(in crate::engine) const KEYWORD_LOSS_MARKER: &str = "keywordLossModification";

/// Whether the latest loss marker of `keyword` on this object is still in
/// force: a later resolved grant of the same keyword, recorded after it,
/// has a later timestamp and restores the keyword (CR 613.7).
fn marker_removes_keyword(definition: &CardDefinition, keyword: &str) -> bool {
    let rules = definition.printed_rules();
    let Some(loss) = rules.iter().rposition(|rule| {
        value_kind(rule) == Some(KEYWORD_LOSS_MARKER) && rule["keyword"].as_str() == Some(keyword)
    }) else {
        return false;
    };
    !rules[loss + 1..].iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility") && value_kind(&rule["ability"]) == Some(keyword)
    })
}

impl GameEngine {
    /// Records an indefinite keyword loss on a battlefield object.
    fn record_keyword_loss_marker(&mut self, instance_id: &str, keyword: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        self.state.players[player_index].battlefield[card_index]
            .definition
            .printed_rules_mut()
            .push(json!({ "kind": KEYWORD_LOSS_MARKER, "keyword": keyword }));
    }

    /// Whether a resolved `loses KEYWORD` effect removes `keyword` from the
    /// permanent now: an until-end-of-turn loss of this turn, or an
    /// indefinite loss marker recorded on the object.
    pub(in crate::engine) fn keyword_removed_by_resolved_effect(
        &self,
        permanent: &CardInstance,
        keyword: &str,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryKeywordLoss")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["keyword"].as_str() == Some(keyword)
                && self.created_rule_active(modifier)
        }) || marker_removes_keyword(&permanent.definition, keyword)
    }
}

/// `{"kind": "chosenOption", "decisionId", "options"}`: the keyword one
/// resolution `chooseOption` decision selects among the same options
/// (CR 608.2d). Every option must be a keyword the grant supports.
/// A rule granted until a turn boundary may name the source of the effect
/// that granted it (`Target creature can't block this creature this turn`,
/// CR 509.1b). That source is fixed when the rule is granted (CR 611.2c): each
/// `grantingSource` selector becomes that one permanent.
fn with_granting_source(rule: &Value, instance_id: &str) -> Value {
    match rule {
        Value::Object(map) if map.get("kind").and_then(Value::as_str) == Some("grantingSource") => {
            json!({ "kind": "permanentInstance", "instanceId": instance_id })
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), with_granting_source(value, instance_id)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| with_granting_source(item, instance_id))
                .collect(),
        ),
        _ => rule.clone(),
    }
}

pub(in crate::engine) fn chosen_keyword_operand_supported(keyword: &Value) -> bool {
    keyword["decisionId"].is_string()
        && keyword["options"].as_array().is_some_and(|options| {
            options.len() >= 2
                && options.iter().all(|option| {
                    option
                        .as_str()
                        .is_some_and(|name| keyword_kind_supported(&json!({ "kind": name })))
                })
        })
}

/// The chosen keyword of a `chosenOption` operand, or `None` for a stated
/// keyword. A missing decision or a value outside the options is an error,
/// never a silently skipped grant.
pub(in crate::engine) fn chosen_keyword(
    keyword: &Value,
    decisions: &BTreeMap<String, Value>,
) -> Result<Option<String>, EngineError> {
    if value_kind(keyword) != Some("chosenOption") {
        return Ok(None);
    }
    let chosen = keyword["decisionId"]
        .as_str()
        .and_then(|id| decisions.get(id))
        .and_then(|value| {
            value
                .as_str()
                .or_else(|| match value.as_array()?.as_slice() {
                    [single] => single.as_str(),
                    _ => None,
                })
        })
        .ok_or_else(|| EngineError::new("grantKeyword reads a missing keyword choice"))?;
    if !keyword["options"]
        .as_array()
        .is_some_and(|options| options.iter().any(|option| option.as_str() == Some(chosen)))
    {
        return Err(EngineError::new(
            "grantKeyword reads a keyword choice outside its options",
        ));
    }
    Ok(Some(chosen.to_string()))
}

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

fn supports_known_effect(effect: &Value) -> bool {
    match value_kind(effect) {
        // CR 611.2c: a resolved `loses KEYWORD` affects the permanents its
        // operand names when it begins: a static selector, or any battlefield
        // object operand (a target, the source, a bound or observed object, a
        // battlefield collection). A card-zone operand stays unsupported.
        Some("removeKeywordsFromPermanents") => {
            (static_object_selector_supported(&effect["objects"])
                || super::battlefield_object_operand_supported(&effect["objects"]))
                && effect["keywords"].as_array().is_some_and(|keywords| {
                    !keywords.is_empty()
                        && keywords.iter().all(|keyword| {
                            keyword.as_str().is_some_and(|keyword| {
                                keyword_kind_supported(&json!({ "kind": keyword }))
                            })
                        })
                })
                && (matches!(
                    value_kind(&effect["duration"]),
                    Some("untilEndOfCurrentTurn" | "permanent")
                ) || (value_kind(&effect["duration"]) == Some("untilNextTurn")
                    && super::super::effect_created_rules::lifetime_supported(&effect["duration"])))
        }

        Some("installLoseAllAbilities") => {
            super::characteristic_object_supported(&effect["object"])
                && (value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                    || condition_durations::object_watched_duration_supported(&effect["duration"])
                    || GameEngine::object_turn_lifetime_supported(&effect["duration"]))
        }
        Some("grantAbility") => {
            let permanent_trigger_supported = (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"]))
                && value_kind(&effect["duration"]) == Some("permanent")
                && (triggered_rule_supported(&effect["ability"])
                    || activated_rule_supported(&effect["ability"])
                    || mana_rule_supported(&effect["ability"])
                    || keyword_rule_supported(&effect["ability"])
                    || value_kind(&effect["ability"]) == Some("staticAbility")
                        && rule_supported(&effect["ability"]));
            let flashback_supported =
                card_selection::flashback_grant_objects_supported(&effect["object"])
                    && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                    && value_kind(&effect["ability"]) == Some("flashback")
                    && value_kind(&effect["ability"]["cost"]) == Some("manaCostOf")
                    && value_kind(&effect["ability"]["cost"]["card"]) == Some("abilitySource");
            // The source or one target gains a triggered ability until end
            // of turn (CR 611.2a); execution appends it to that object.
            let temporary_trigger_supported = (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"]))
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                && triggered_rule_supported(&effect["ability"]);
            let temporary_static_supported = matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"]);
            let temporary_static_supported = temporary_static_supported
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                && value_kind(&effect["ability"]) == Some("staticAbility")
                && rule_supported(&with_granting_source(&effect["ability"], "granting-source"));
            // A temporary granted rule is appended to each affected permanent's
            // rules and removed at cleanup, whatever its kind (CR 113.1, 611.2c).
            let temporary_collection_supported = value_kind(&effect["object"])
                == Some("eachPermanent")
                && effect["object"]
                    .get("player")
                    .is_none_or(player_reference_supported)
                && card_filter_supported(&effect["object"]["where"])
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                && (triggered_rule_supported(&effect["ability"])
                    || activated_rule_supported(&effect["ability"])
                    || mana_rule_supported(&effect["ability"])
                    || keyword_rule_supported(&effect["ability"])
                    || value_kind(&effect["ability"]) == Some("staticAbility")
                        && rule_supported(&with_granting_source(
                            &effect["ability"],
                            "granting-source",
                        )));
            let temporary_single_supported = (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"]))
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                && (activated_rule_supported(&effect["ability"])
                    || mana_rule_supported(&effect["ability"])
                    // A granted parameterized keyword (CR 702.1): Ward,
                    // protection or a count keyword read from the rules.
                    || keyword_rule_supported(&effect["ability"]));
            // CR 611.2b: one target or the source has the rule for as long
            // as a watched state holds (`For as long as that land has a
            // blaze counter on it, it has "..."`); the rule carries its
            // watch and ends at the state check after the state stops.
            let watched_single_supported = (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"]))
                && condition_durations::object_watched_duration_supported(&effect["duration"])
                && (triggered_rule_supported(&effect["ability"])
                    || activated_rule_supported(&effect["ability"])
                    || mana_rule_supported(&effect["ability"])
                    || keyword_rule_supported(&effect["ability"])
                    || value_kind(&effect["ability"]) == Some("staticAbility")
                        && rule_supported(&effect["ability"]));
            // CR 611.2c: an indefinite grant to the permanents a bound
            // operand names when the effect begins (`They gain decayed`).
            let permanent_bound_supported = matches!(
                value_kind(&effect["object"]),
                Some("boundObjects" | "singleBoundObject" | "boundObject")
            ) && effect["object"]["binding"].is_string()
                && super::battlefield_object_operand_supported(&effect["object"])
                && value_kind(&effect["duration"]) == Some("permanent")
                && (triggered_rule_supported(&effect["ability"])
                    || activated_rule_supported(&effect["ability"])
                    || mana_rule_supported(&effect["ability"])
                    || keyword_rule_supported(&effect["ability"])
                    || value_kind(&effect["ability"]) == Some("staticAbility")
                        && rule_supported(&effect["ability"]));
            // A complete rule granted to every object a battlefield operand
            // names (one target, the declared targets, a bound or queried
            // set), fixed when the effect begins (CR 611.2c), until the
            // turn ends or until a player's next turn (CR 611.2a).
            let turn_window_supported =
                (super::battlefield_object_operand_supported(&effect["object"])
                    || (value_kind(&effect["object"]) == Some("eachPermanent")
                        && card_filter_supported(&effect["object"]["where"])))
                    && (value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                        || GameEngine::object_turn_lifetime_supported(&effect["duration"]))
                    && (triggered_rule_supported(&effect["ability"])
                        || activated_rule_supported(&effect["ability"])
                        || mana_rule_supported(&effect["ability"])
                        || keyword_rule_supported(&effect["ability"])
                        || value_kind(&effect["ability"]) == Some("staticAbility")
                            && rule_supported(&effect["ability"]));
            permanent_trigger_supported
                || permanent_bound_supported
                || turn_window_supported
                || watched_single_supported
                || flashback_supported
                || temporary_trigger_supported
                || temporary_static_supported
                || temporary_collection_supported
                || temporary_single_supported
        }
        // CR 613.1f: the source loses one stated ability indefinitely.
        Some("removeAbility") => {
            matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) && value_kind(&effect["duration"]) == Some("permanent")
                && rule_supported(&effect["ability"])
        }
        Some("replaceAbility") => {
            matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) && value_kind(&effect["duration"]) == Some("permanent")
                && rule_supported(&effect["from"])
                && rule_supported(&effect["to"])
        }
        Some("grantProtection") => {
            target_reference_supported(&effect["object"])
                && protection_qualities_supported(&effect["from"])
                && (value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                    || value_kind(&effect["duration"]) == Some("untilNextTurn")
                        && player_reference_supported(&effect["duration"]["player"]))
        }
        Some("grantPlayerProtection") => {
            player_reference_supported(&effect["player"])
                && effect["from"].as_array().is_some_and(|qualities| {
                    qualities.len() == 1 && qualities[0].as_str() == Some("everything")
                })
                && value_kind(&effect["duration"]) == Some("untilNextTurn")
                && player_reference_supported(&effect["duration"]["player"])
        }
        Some("grantKeyword") => {
            let supported_keyword = if effect["keyword"].as_str() == Some("annihilator") {
                integer_value(&effect["quantity"]).is_some_and(|quantity| quantity > 0)
            } else if value_kind(&effect["keyword"]) == Some("chosenOption") {
                chosen_keyword_operand_supported(&effect["keyword"])
            } else {
                effect["keyword"]
                    .as_str()
                    .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
            };
            (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || entry_observation::observed_object_reference_supported(&effect["object"])
                || target_reference_supported(&effect["object"])
                || object_expression_supported(&effect["object"])
                || (value_kind(&effect["object"]) == Some("eachPermanent")
                    && card_filter_supported(&effect["object"]["where"]))
                || object_relation_eval::related_collection_supported(&effect["object"]))
                && supported_keyword
                && (matches!(
                    value_kind(&effect["duration"]),
                    Some("untilEndOfCurrentTurn" | "untilNextTurn" | "permanent")
                ) || condition_durations::object_watched_duration_supported(
                    &effect["duration"],
                ))
                && (value_kind(&effect["duration"]) != Some("untilNextTurn")
                    || player_reference_supported(&effect["duration"]["player"]))
        }

        Some("grantSourceOtherAbilities") => target_reference_supported(&effect["object"]),
        // The affected set is any battlefield object operand, locked in at
        // resolution (CR 611.2c).
        Some("loseAllAbilitiesPermanently") => {
            super::battlefield_object_operand_supported(&effect["object"])
        }
        Some("grantKeywordToTargets") => {
            value_kind(&effect["objects"]) == Some("chosenTargets")
                && effect["objects"]["id"].is_string()
                && effect["keyword"]
                    .as_str()
                    .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
        }
        Some("grantKeywordToAttackingPermanents") => {
            player_reference_supported(&effect["player"])
                && permanent_filter_supported(&effect["where"])
                && integer_value(&effect["minimumPower"]).is_some_and(|power| power >= 0)
                && effect["keyword"]
                    .as_str()
                    .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
        }
        Some("grantKeywordToTriggeringAttackers") => {
            effect["keyword"]
                .as_str()
                .is_some_and(|keyword| keyword_kind_supported(&json!({ "kind": keyword })))
                && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
        }
        _ => false,
    }
}

impl GameEngine {
    pub(super) fn execute_keyword_modification_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.execute_keyword_modification_domain_known(
            effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )
        .map(|()| true)
    }

    fn execute_keyword_modification_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(effect) {
            Some("removeKeywordsFromPermanents") => {
                let keywords = effect["keywords"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                // CR 611.2c: the affected set is locked in at resolution.
                let targets = if matches!(
                    value_kind(&effect["objects"]),
                    Some("permanents" | "attachedPermanent" | "spells")
                ) {
                    self.state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|permanent| {
                            Self::static_selector_matches(
                                &stack_object.card,
                                &effect["objects"],
                                permanent,
                            )
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>()
                } else {
                    self.battlefield_operand_ids(
                        &effect["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )?
                };
                let lasts_indefinitely = value_kind(&effect["duration"]) == Some("permanent");
                // The loss ends with the turn, or before its player's next
                // turn begins (`until your next turn`, CR 611.2a).
                let lifetime = if value_kind(&effect["duration"]) == Some("untilNextTurn") {
                    self.created_rule_lifetime(&effect["duration"], stack_object, bindings)
                } else {
                    json!({ "expiresAfterTurn": self.state.turn_number })
                };
                for instance_id in targets {
                    for keyword in &keywords {
                        if lasts_indefinitely {
                            self.record_keyword_loss_marker(&instance_id, keyword);
                        } else {
                            let mut modifier = json!({
                                "kind": "temporaryKeywordLoss",
                                "cardInstanceId": instance_id,
                                "keyword": keyword,
                            });
                            if let (Some(modifier), Some(lifetime)) =
                                (modifier.as_object_mut(), lifetime.as_object())
                            {
                                modifier.extend(lifetime.clone());
                            }
                            self.state.rule_modifiers.push(modifier);
                        }
                    }
                    self.record_event(
                        "keywordsRemoved",
                        Some(stack_object.controller.clone()),
                        Some(instance_id),
                        json!({ "keywords": keywords, "duration": effect["duration"] }),
                    );
                }
            }
            Some("installLoseAllAbilities") => {
                // CR 611.2c: the affected set is locked in at resolution.
                for instance_id in self.characteristic_object_ids(
                    &effect["object"],
                    stack_object,
                    bindings,
                    decisions,
                ) {
                    // CR 611.2b: a watched state bounds the loss instead of
                    // the turn.
                    if condition_durations::is_watched_duration(&effect["duration"]) {
                        match self.begin_object_watched_duration(
                            &effect["duration"],
                            stack_object,
                            &instance_id,
                        ) {
                            condition_durations::WatchedDurationStart::Watch(watch) => {
                                let mut modifier = json!({
                                    "kind": "loseAllAbilities",
                                    "cardInstanceId": instance_id,
                                });
                                modifier[condition_durations::WATCH_FIELD] = watch;
                                self.state.rule_modifiers.push(modifier);
                            }
                            condition_durations::WatchedDurationStart::NeverStarts
                            | condition_durations::WatchedDurationStart::Unwatched => {}
                        }
                        continue;
                    }
                    let mut modifier = json!({
                        "kind": "loseAllAbilities",
                        "cardInstanceId": instance_id,
                    });
                    // CR 611.2a: `until your next turn` ends as that turn
                    // begins; otherwise the loss ends with this turn.
                    if !self.stamp_object_turn_lifetime(
                        &mut modifier,
                        &effect["duration"],
                        stack_object,
                        bindings,
                    )? {
                        modifier["expiresAfterTurn"] = Value::from(self.state.turn_number);
                    }
                    self.state.rule_modifiers.push(modifier);
                }
            }
            Some("grantAbility") => {
                if value_kind(&effect["ability"]) == Some("flashback") {
                    self.grant_flashback_until_end_of_turn(
                        effect,
                        stack_object,
                        bindings,
                        decisions,
                    )?;
                } else if condition_durations::is_watched_duration(&effect["duration"]) {
                    // CR 611.2b: the granted rule carries the watch of its
                    // window on the incarnation it was granted to; the
                    // state check removes it once the watch fails.
                    let instance_id = if matches!(
                        value_kind(&effect["object"]),
                        Some("self" | "abilitySource")
                    ) {
                        Some(stack_object.card.instance_id.clone())
                    } else {
                        self.resolve_target(&effect["object"], stack_object, bindings)
                            .and_then(|target| match target {
                                TargetRef::Permanent { instance_id } => Some(instance_id),
                                _ => None,
                            })
                    };
                    if let Some(instance_id) = instance_id
                        && let condition_durations::WatchedDurationStart::Watch(watch) = self
                            .begin_object_watched_duration(
                                &effect["duration"],
                                stack_object,
                                &instance_id,
                            )
                        && let Some((player_index, card_index)) =
                            self.permanent_position(&instance_id)
                    {
                        let mut ability = effect["ability"].clone();
                        ability[condition_durations::WATCH_FIELD] = watch;
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(ability.clone());
                        self.record_event(
                            "abilityGranted",
                            Some(stack_object.controller.clone()),
                            Some(instance_id),
                            json!({ "ability": ability, "duration": effect["duration"] }),
                        );
                    }
                } else if value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
                    || value_kind(&effect["duration"]) == Some("untilNextTurn")
                {
                    let instance_ids = if matches!(
                        value_kind(&effect["object"]),
                        Some("self" | "abilitySource")
                    ) {
                        vec![stack_object.card.instance_id.clone()]
                    } else if value_kind(&effect["object"]) == Some("eachPermanent") {
                        // The affected set is fixed on resolution (CR 611.2c).
                        let selected_players = effect["object"]
                            .get("player")
                            .map(|player| self.resolve_players(player, stack_object, bindings));
                        self.state
                            .players
                            .iter()
                            .flat_map(|player| player.battlefield.iter())
                            .filter(|permanent| {
                                (!effect["object"]["excludeSource"].as_bool().unwrap_or(false)
                                    || permanent.instance_id != stack_object.card.instance_id)
                                    && selected_players.as_ref().is_none_or(|players| {
                                        players.contains(&permanent.controller)
                                    })
                                    && self.permanent_matches_effective_filter(
                                        permanent,
                                        &effect["object"]["where"],
                                    )
                            })
                            .map(|permanent| permanent.instance_id.clone())
                            .collect()
                    } else {
                        // One target, the declared targets, a bound or
                        // queried set: the battlefield objects it names now
                        // (CR 611.2c).
                        self.battlefield_operand_ids(
                            &effect["object"],
                            stack_object,
                            bindings,
                            decisions,
                        )?
                    };
                    // CR 611.2a: `until your next turn` ends as that turn
                    // begins; otherwise the rule ends with this turn.
                    let mut lifetime = json!({});
                    if !self.stamp_object_turn_lifetime(
                        &mut lifetime,
                        &effect["duration"],
                        stack_object,
                        bindings,
                    )? {
                        lifetime["temporaryUntilTurn"] = Value::from(self.state.turn_number);
                    }
                    for instance_id in instance_ids {
                        let Some((player_index, card_index)) =
                            self.permanent_position(&instance_id)
                        else {
                            continue;
                        };
                        let mut ability = with_granting_source(
                            &effect["ability"],
                            &stack_object.card.instance_id,
                        );
                        if let (Some(ability), Some(lifetime)) =
                            (ability.as_object_mut(), lifetime.as_object())
                        {
                            ability.extend(lifetime.clone());
                        }
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(ability.clone());
                        self.record_event(
                            "abilityGranted",
                            Some(stack_object.controller.clone()),
                            Some(instance_id),
                            json!({ "ability": ability, "duration": effect["duration"] }),
                        );
                    }
                } else if value_kind(&effect["duration"]) == Some("permanent")
                    && matches!(
                        value_kind(&effect["object"]),
                        Some("boundObjects" | "singleBoundObject" | "boundObject")
                    )
                {
                    // The permanents the bound operand names now (CR 611.2c).
                    let instance_ids = self.battlefield_operand_ids(
                        &effect["object"],
                        stack_object,
                        bindings,
                        decisions,
                    )?;
                    for instance_id in instance_ids {
                        let Some((player_index, card_index)) =
                            self.permanent_position(&instance_id)
                        else {
                            continue;
                        };
                        let ability = effect["ability"].clone();
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(granting_source::granted_by_effect(&ability));
                        self.record_event(
                            "abilityGranted",
                            Some(stack_object.controller.clone()),
                            Some(instance_id),
                            json!({ "ability": ability, "duration": effect["duration"] }),
                        );
                    }
                } else if matches!(
                    value_kind(&effect["object"]),
                    Some("self" | "abilitySource")
                ) && let Some((player_index, card_index)) =
                    self.permanent_position(&stack_object.card.instance_id)
                {
                    let ability = effect["ability"].clone();
                    self.state.players[player_index].battlefield[card_index]
                        .definition
                        .printed_rules_mut()
                        .push(granting_source::granted_by_effect(&ability));
                    self.record_event(
                        "abilityGranted",
                        Some(stack_object.controller.clone()),
                        Some(stack_object.card.instance_id.clone()),
                        json!({ "ability": ability, "duration": effect["duration"] }),
                    );
                }
            }
            Some("removeAbility") => {
                // The rule the object has (CR 613.1f); an object that no
                // longer has it loses nothing.
                if let Some((player_index, card_index)) =
                    self.permanent_position(&stack_object.card.instance_id)
                {
                    let permanent = &mut self.state.players[player_index].battlefield[card_index];
                    if let Some(rule_index) =
                        permanent
                            .definition
                            .printed_rules()
                            .iter()
                            .position(|rule| {
                                rule == &effect["ability"]
                                    || *rule
                                        == granting_source::granted_by_effect(&effect["ability"])
                            })
                    {
                        permanent.definition.printed_rules_mut().remove(rule_index);
                        self.record_event(
                            "abilityRemoved",
                            Some(stack_object.controller.clone()),
                            Some(stack_object.card.instance_id.clone()),
                            json!({
                                "ability": effect["ability"],
                                "duration": effect["duration"],
                            }),
                        );
                    }
                }
            }
            Some("replaceAbility") => {
                if matches!(
                    value_kind(&effect["object"]),
                    Some("self" | "abilitySource")
                ) && let Some((player_index, card_index)) =
                    self.permanent_position(&stack_object.card.instance_id)
                {
                    let from = &effect["from"];
                    let to = effect["to"].clone();
                    let permanent = &mut self.state.players[player_index].battlefield[card_index];
                    if let Some(rule_index) = permanent
                        .definition
                        .printed_rules()
                        .iter()
                        .position(|rule| rule == from)
                    {
                        permanent.definition.printed_rules_mut()[rule_index] = to.clone();
                        self.record_event(
                            "abilityReplaced",
                            Some(stack_object.controller.clone()),
                            Some(stack_object.card.instance_id.clone()),
                            json!({
                                "from": from,
                                "to": to,
                                "duration": effect["duration"],
                            }),
                        );
                    }
                }
            }
            Some("grantProtection") => {
                let Some(TargetRef::Permanent { instance_id }) =
                    self.resolve_target(&effect["object"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let qualities = effect["from"].as_array().cloned().unwrap_or_default();
                // Bound to the incarnation it was granted to (CR 400.7).
                let incarnation = self
                    .permanent_position(&instance_id)
                    .map(|(player, card)| {
                        Self::incarnation_binding(&self.state.players[player].battlefield[card])
                    })
                    .unwrap_or(Value::Null);
                let mut modifier = json!({
                    "kind": "temporaryProtection",
                    "cardInstanceId": instance_id,
                    "zoneIdentity": incarnation,
                    "from": qualities,
                });
                if value_kind(&effect["duration"]) == Some("untilNextTurn") {
                    if let Some(player_id) =
                        self.resolve_player(&effect["duration"]["player"], stack_object, bindings)
                    {
                        modifier["expiresAtTurnStart"] = Value::String(player_id);
                    }
                } else {
                    modifier["expiresAfterTurn"] = Value::from(self.state.turn_number);
                }
                self.state.rule_modifiers.push(modifier);
            }
            Some("grantPlayerProtection") => {
                let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some(expiry_player_id) =
                    self.resolve_player(&effect["duration"]["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                self.state.rule_modifiers.push(json!({
                    "kind": "protectionFromEverything",
                    "playerId": player_id,
                    "expiresAtTurnStart": expiry_player_id,
                }));
            }

            Some("loseAllAbilitiesPermanently") => {
                // CR 611.2c: every object of the operand, locked in now.
                for instance_id in self.battlefield_operand_ids(
                    &effect["object"],
                    stack_object,
                    bindings,
                    decisions,
                )? {
                    let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    else {
                        continue;
                    };
                    self.state.players[player_index].battlefield[card_index]
                        .definition
                        .printed_rules_mut()
                        .push(json!({
                            "kind": "staticAbility",
                            "source": { "kind": "self" },
                            "activeWhile": {
                                "kind": "inZone",
                                "object": { "kind": "self" },
                                "zone": { "kind": "battlefield" },
                            },
                            "modifiers": [{
                                "kind": "loseAllAbilities",
                                "objects": { "kind": "self" },
                            }],
                        }));
                }
            }
            Some("grantSourceOtherAbilities") => {
                let Some(TargetRef::Permanent { instance_id }) =
                    self.resolve_target(&effect["object"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                    return Ok(());
                };
                let current_ability = stack_object.ability_rule.as_ref();
                let granted = stack_object
                    .card
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| current_ability != Some(*rule))
                    .cloned()
                    .collect::<Vec<_>>();
                self.state.players[player_index].battlefield[card_index]
                    .definition
                    .printed_rules_mut()
                    .extend(granted);
            }
            Some("grantKeyword") => {
                let selected_players = effect["object"]
                    .get("player")
                    .map(|player| self.resolve_players(player, stack_object, bindings));
                let chosen_type = (value_kind(&effect["object"]["where"])
                    == Some("chosenCreatureType"))
                .then(|| {
                    effect["object"]["where"]["decisionId"]
                        .as_str()
                        .and_then(|decision_id| decisions.get(decision_id))
                        .and_then(|value| {
                            value.as_str().or_else(|| {
                                value
                                    .as_array()
                                    .and_then(|values| values.first())
                                    .and_then(Value::as_str)
                            })
                        })
                        .map(ToOwned::to_owned)
                })
                .flatten();
                let instance_ids = match self.prepare_permanent_action_subject(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                )? {
                    permanent_subject::PermanentSubjectResolution::Unavailable => {
                        return Ok(());
                    }
                    permanent_subject::PermanentSubjectResolution::Resolved(ids) => ids,
                    permanent_subject::PermanentSubjectResolution::Historical => {
                        if matches!(
                            value_kind(&effect["object"]),
                            Some("self" | "abilitySource")
                        ) {
                            vec![stack_object.card.instance_id.clone()]
                        } else if value_kind(&effect["object"]) == Some("eachPermanent")
                            && object_relation_eval::filter_has_relation(&effect["object"]["where"])
                        {
                            // A relation (`blocking or blocked by this
                            // creature`) is prepared by the runtime collection.
                            self.resolve_runtime_object_ids_checked(
                                &effect["object"],
                                stack_object,
                                bindings,
                                decisions,
                            )?
                        } else if value_kind(&effect["object"]) == Some("eachPermanent") {
                            self.state
                                .players
                                .iter()
                                .flat_map(|player| player.battlefield.iter())
                                .filter(|permanent| {
                                    (!effect["object"]["excludeSource"].as_bool().unwrap_or(false)
                                        || permanent.instance_id != stack_object.card.instance_id)
                                        && selected_players.as_ref().is_none_or(|players| {
                                            players.contains(&permanent.controller)
                                        })
                                        && chosen_type.as_ref().map_or_else(
                                            || {
                                                self.permanent_matches_effective_filter(
                                                    permanent,
                                                    &effect["object"]["where"],
                                                )
                                            },
                                            |creature_type| {
                                                self.permanent_has_changeling(permanent)
                                                    || type_line_contains(
                                                        &permanent.definition.type_line,
                                                        creature_type,
                                                    )
                                            },
                                        )
                                })
                                .map(|permanent| permanent.instance_id.clone())
                                .collect::<Vec<_>>()
                        } else if object_expression_supported(&effect["object"]) {
                            self.resolve_runtime_object_ids(
                                &effect["object"],
                                stack_object,
                                bindings,
                                decisions,
                            )
                            .unwrap_or_default()
                        } else {
                            self.resolve_target(&effect["object"], stack_object, bindings)
                                .and_then(|target| match target {
                                    TargetRef::Permanent { instance_id }
                                    | TargetRef::Card { instance_id } => Some(vec![instance_id]),
                                    _ => None,
                                })
                                .unwrap_or_default()
                        }
                    }
                };
                let keyword = match chosen_keyword(&effect["keyword"], decisions)? {
                    Some(chosen) => chosen,
                    None => effect["keyword"].as_str().unwrap_or_default().to_string(),
                };
                let keyword = keyword.as_str();
                let temporary = value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn");
                // CR 611.2b: a watched source state bounds the grant.
                let watch = match self.begin_watched_duration(&effect["duration"], stack_object) {
                    condition_durations::WatchedDurationStart::NeverStarts => return Ok(()),
                    condition_durations::WatchedDurationStart::Watch(watch) => Some(watch),
                    condition_durations::WatchedDurationStart::Unwatched => None,
                };
                let expires_before_turn = if watch.is_some() {
                    Some(condition_durations::WATCHED_EXPIRY_TURN)
                } else {
                    self.permanent_action_expiry_turn(&effect["duration"], stack_object, bindings)?
                };
                // A counter window watches each affected object on its own
                // (CR 611.2b, 400.7).
                let per_object = condition_durations::is_watched_duration(&effect["duration"])
                    && !condition_durations::watched_duration_supported(&effect["duration"]);
                let expires_before_turn = if per_object {
                    Some(condition_durations::WATCHED_EXPIRY_TURN)
                } else {
                    expires_before_turn
                };
                for instance_id in instance_ids {
                    let watch = if per_object {
                        match self.begin_object_watched_duration(
                            &effect["duration"],
                            stack_object,
                            &instance_id,
                        ) {
                            condition_durations::WatchedDurationStart::Watch(watch) => Some(watch),
                            condition_durations::WatchedDurationStart::NeverStarts
                            | condition_durations::WatchedDurationStart::Unwatched => continue,
                        }
                    } else {
                        watch.clone()
                    };
                    if let Some(expires_before_turn) = expires_before_turn {
                        let mut modifier = json!({
                            "kind": "temporaryKeywordUntilTurn",
                            "cardInstanceId": instance_id,
                            "keyword": keyword,
                            "expiresBeforeTurn": expires_before_turn,
                        });
                        if let Some(watch) = &watch {
                            modifier[condition_durations::WATCH_FIELD] = watch.clone();
                        }
                        self.state.rule_modifiers.push(modifier);
                    } else if let Some((player_index, card_index)) =
                        self.permanent_position(&instance_id)
                    {
                        let mut rule = json!({
                            "kind": "keywordAbility",
                            "source": { "kind": "self" },
                            "ability": { "kind": keyword },
                        });
                        if let Some(quantity) = effect.get("quantity") {
                            rule["ability"]["quantity"] = quantity.clone();
                        }
                        if temporary {
                            rule["temporaryUntilTurn"] = Value::from(self.state.turn_number);
                        }
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(rule);
                    }
                }
            }
            Some("grantKeywordToTargets") => {
                let keyword = effect["keyword"].as_str().unwrap_or_default();
                let instance_ids = self
                    .resolve_runtime_object_ids(
                        &effect["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default();
                for instance_id in instance_ids {
                    if let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    {
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(json!({
                                "kind": "keywordAbility",
                                "source": { "kind": "self" },
                                "ability": { "kind": keyword },
                                "temporaryUntilTurn": self.state.turn_number,
                            }));
                    }
                }
            }
            Some("grantKeywordToAttackingPermanents") => {
                let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let minimum_power = integer_value(&effect["minimumPower"])
                    .and_then(|power| i32::try_from(power).ok())
                    .unwrap_or(0);
                let instance_ids = self
                    .state
                    .combat
                    .attackers
                    .iter()
                    .filter_map(|attacker| {
                        self.permanent_position(&attacker.attacker_id).and_then(
                            |(player_index, card_index)| {
                                let permanent =
                                    &self.state.players[player_index].battlefield[card_index];
                                (permanent.controller == player_id
                                    && matches_permanent_filter(permanent, &effect["where"])
                                    && self.current_power(permanent) >= minimum_power)
                                    .then(|| permanent.instance_id.clone())
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                let keyword = effect["keyword"].as_str().unwrap_or_default();
                for instance_id in instance_ids {
                    if let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    {
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(json!({
                                "kind": "keywordAbility",
                                "source": { "kind": "self" },
                                "ability": { "kind": keyword },
                                "temporaryUntilTurn": self.state.turn_number,
                            }));
                    }
                }
            }
            Some("grantKeywordToTriggeringAttackers") => {
                let keyword = effect["keyword"].as_str().unwrap_or_default();
                let instance_ids = stack_object.decisions["triggeringAttackerIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                for instance_id in instance_ids {
                    if let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    {
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .printed_rules_mut()
                            .push(json!({
                                "kind": "keywordAbility",
                                "source": { "kind": "self" },
                                "ability": { "kind": keyword },
                                "temporaryUntilTurn": self.state.turn_number,
                            }));
                    }
                }
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "keyword_modification_tests.rs"]
mod tests;

impl GameEngine {
    /// `the first SPELL you cast each turn has KEYWORD`: a spell grant
    /// marked `firstEachTurn` applies to a spell `player_id` casts only while
    /// no spell matching `filter` was cast by that player earlier this turn
    /// (the cast being evaluated is recorded after its keywords are read).
    /// An unmarked grant always applies.
    pub(in crate::engine) fn spell_grant_ordinal_open(
        &self,
        modifier: &Value,
        player_id: &str,
        filter: &Value,
    ) -> bool {
        !modifier["firstEachTurn"].as_bool().unwrap_or(false)
            || !self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "spellCast"
                    && event.player_id.as_deref() == Some(player_id)
                    && spell_cast_event_matches_filter(event, filter)
            })
    }

    /// A keyword a static `grantKeywordToSpells` gives a spell controlled by
    /// `controller_id` on the stack (CR 702.2b, 702.15b: lifelink and
    /// deathtouch of a resolving spell's damage).
    pub(in crate::engine) fn spell_has_granted_keyword(
        &self,
        spell: &CardDefinition,
        controller_id: &str,
        keyword: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("grantKeywordToSpells")
                    && modifier["keyword"].as_str() == Some(keyword)
                    && self.event_player_reference_matches(
                        &modifier["player"],
                        source,
                        controller_id,
                    )
                    && Self::static_card_filter_matches(source, spell, &modifier["where"])
            })
    }
}
