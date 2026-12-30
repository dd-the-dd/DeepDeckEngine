//! Replacement effects for permanents entering the battlefield.

mod decisions;
mod entering_source_operands;
#[cfg(test)]
#[path = "entry_continuation_tests.rs"]
mod entry_continuation_tests;
#[cfg(test)]
#[path = "entry_cost_tests.rs"]
mod entry_cost_tests;
mod reflexive;

use super::super::*;

/// The decision of a spell on the stack that lists the counters cast
/// triggers granted the permanent it becomes (CR 614.1c). Written by the
/// `addTriggeringSpellEntryCounters` effect (`stack_object_rules.rs`).
pub(in crate::engine) const SPELL_ENTRY_COUNTERS: &str = "spellEntryCounters";

impl GameEngine {
    /// Entry replacements of an entry path that always puts the object onto
    /// the battlefield. A replacement that sends the object to its owner's
    /// graveyard instead (CR 614.1c, 614.12) needs a path that can move it
    /// there (`apply_enter_replacements_allowing_replaced_entry`); on any
    /// other path it is an explicit error, never a silent entry.
    pub(in crate::engine) fn apply_enter_replacements(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.apply_enter_replacements_with_decisions(card, provider, &BTreeMap::new())?;
        if card
            .flags
            .get("enterGraveyardInstead")
            .copied()
            .unwrap_or(false)
        {
            return Err(EngineError::new(format!(
                "the entry of {} was replaced by its owner's graveyard on an entry path that cannot move it there",
                card.instance_id
            )));
        }
        Ok(())
    }

    /// Entry replacements of a path that moves the object to its owner's
    /// graveyard when a replacement replaced its entry (the caller reads and
    /// removes `enterGraveyardInstead`).
    pub(in crate::engine) fn apply_enter_replacements_allowing_replaced_entry(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.apply_enter_replacements_with_decisions(card, provider, &BTreeMap::new())
    }

    /// Entry replacements of a path that moves a card out of a zone onto
    /// the battlefield (reanimation, a put from a hand or library, a return
    /// from exile, a blink). When a replacement sends the card to its
    /// owner's graveyard instead (CR 614.1c, 614.12: `If you don't, put it
    /// into its owner's graveyard`), the card goes there as the same move's
    /// destination and `None` is returned; the caller does not put it onto
    /// the battlefield.
    pub(in crate::engine) fn apply_enter_replacements_to_moving_card(
        &mut self,
        mut moved: crate::engine::card_zone_transition::OwnedMovementCard,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<crate::engine::card_zone_transition::OwnedMovementCard>, EngineError> {
        self.apply_enter_replacements_allowing_replaced_entry(&mut moved.card, provider)?;
        if !moved
            .card
            .flags
            .remove("enterGraveyardInstead")
            .unwrap_or(false)
        {
            return Ok(Some(moved));
        }
        let card_id = moved.card.instance_id.clone();
        let controller = moved.card.controller.clone();
        crate::engine::card_zone_transition::reset_owned_movement_card(&mut moved)?;
        let owner_index = self.player_index(&moved.card.owner)?;
        let plan =
            self.prepare_graveyard_destination_with(owner_index, &moved.card, Some(provider))?;
        let entered_graveyard =
            self.put_owned_card_into_prepared_graveyard(owner_index, moved, plan)?;
        self.record_event(
            "permanentEntryReplaced",
            Some(controller),
            Some(card_id),
            json!({ "destination": if entered_graveyard { "graveyard" } else { "exile" } }),
        );
        Ok(None)
    }

    /// Entry replacements of a token being created. A token whose entry is
    /// replaced by its owner's graveyard goes there and ceases to exist as
    /// it does (CR 111.7, 704.5d): `false`, and it is not created on the
    /// battlefield.
    pub(in crate::engine) fn apply_enter_replacements_to_token(
        &mut self,
        token: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.apply_enter_replacements_allowing_replaced_entry(token, provider)?;
        if !token.flags.remove("enterGraveyardInstead").unwrap_or(false) {
            return Ok(true);
        }
        self.record_event(
            "permanentEntryReplaced",
            Some(token.controller.clone()),
            Some(token.instance_id.clone()),
            json!({ "destination": "graveyard", "token": true }),
        );
        Ok(false)
    }

    pub(in crate::engine) fn apply_outer_enter_replacements_with_decisions(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        initial_decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        // An ability defining the card's characteristics outside the
        // battlefield stops as it enters (CR 604.3).
        crate::engine::off_battlefield_characteristics::restore_battlefield_characteristics(card);
        let prepared_initial_decisions = nominal_choices::prepare_entry_creature_type_bindings(
            &card.definition,
            initial_decisions,
        )?;
        let initial_decisions = prepared_initial_decisions.as_ref();
        // CR 702.145b: at night a daybound double-faced permanent enters
        // transformed; its other entry modifications read the back face.
        self.enter_transformed_at_night(card);
        // CR 616.1c, 707.9: an entry as a copy applies before every other
        // entry modification; the copied values then define the rules the
        // entering object's own replacements read. With several sources the
        // affected object's controller chooses which one applies (CR 616.1).
        let copy_sources = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("permanentsEnterAsCopy")
                    && source.instance_id != card.instance_id
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && (modifier["objects"]["controller"].is_null()
                        || self.event_player_reference_matches(
                            &modifier["objects"]["controller"],
                            source,
                            &card.controller,
                        ))
            })
            .map(|(source, _)| source)
            .collect::<Vec<_>>();
        if let Some(copied) = self
            .choose_entry_copy_source(card, provider, copy_sources)?
            .map(|source| Self::copiable_values(&source))
        {
            // CR 707.2, 111.1: a token entering as a copy is still a token.
            let token = card.definition.is_token;
            card.printed_definition = Some(card.definition.clone());
            card.definition = copied.into();
            card.definition.is_token = token;
        }
        let entering_counter_modifiers = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("addEnteringCounters")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && self.event_player_reference_matches(
                        &modifier["objects"]["controller"],
                        source,
                        &card.controller,
                    )
                    && (!modifier["objects"]["excludeSource"]
                        .as_bool()
                        .unwrap_or(false)
                        || source.instance_id != card.instance_id)
            })
            .map(|(source, modifier)| (source.clone(), modifier.clone()))
            .collect::<Vec<_>>();
        for (source, modifier) in entering_counter_modifiers {
            let counter = modifier["counter"].as_str().unwrap_or_default();
            let count = self
                .numeric_expression_with_source_and_decisions(
                    &modifier["count"],
                    &source.controller,
                    Some(&source),
                    initial_decisions,
                )
                .unwrap_or(0)
                .max(0);
            let count = count;
            if !counter.is_empty() && count > 0 {
                *card.counters.entry(counter.to_string()).or_default() += count;
            }
        }
        // CR 614.1c, 400.7: the additional counters a cast trigger granted
        // this spell (`Whenever you cast a creature spell, that creature
        // enters with ...`) are recorded on the resolving stack object
        // (`addTriggeringSpellEntryCounters`), so they reach exactly the
        // permanent that spell becomes; a countered spell takes them away.
        for grant in initial_decisions
            .get(SPELL_ENTRY_COUNTERS)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let counter = grant["counter"].as_str().unwrap_or_default();
            let count = integer_value(&grant["count"]).unwrap_or(0).max(0);
            if !counter.is_empty() && count > 0 {
                *card.counters.entry(counter.to_string()).or_default() += count;
            }
        }
        let venser_counter_count = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("venserAdditionalEnteringCounters")
                    && source.controller == card.controller
                    && is_creature(&card.definition)
                    && !card.definition.is_token
                    && !card.flags.get("wasCastFromHand").copied().unwrap_or(false)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["count"]))
            .sum::<i32>();
        let venser_counter_count = venser_counter_count;
        if venser_counter_count > 0 {
            *card.counters.entry("+1/+1".to_string()).or_default() += venser_counter_count;
        }
        if self
            .shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("permanentsEnterTapped")
                    && value_kind(&modifier["objects"]) == Some("permanents")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && (modifier["objects"]["controller"].is_null()
                        || self.event_player_reference_matches(
                            &modifier["objects"]["controller"],
                            source,
                            &card.controller,
                        ))
            })
        {
            card.tapped = true;
        }
        // CR 614.12: a permanent's own `NAME enters tapped and ...` applies
        // to its entry, read from the characteristics it enters with.
        if card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("staticAbility")
                && rule["modifiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|modifier| {
                        value_kind(modifier) == Some("permanentsEnterTapped")
                            && value_kind(&modifier["objects"]) == Some("self")
                    })
        }) {
            card.tapped = true;
        }
        if is_land(&card.definition)
            && !card.definition.type_line.starts_with("Basic ")
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("nonbasicLandsEnterTapped"))
        {
            card.tapped = true;
        }
        let mut replacement_rules = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| replacement_rule_supported(rule))
            .cloned()
            .collect::<std::collections::VecDeque<_>>();
        while let Some(rule) = replacement_rules.pop_front() {
            let mut decisions = initial_decisions.clone();
            for decision in rule["decisions"].as_array().into_iter().flatten() {
                let decision_id = decision["id"].as_str().unwrap_or("replacementChoice");
                if decisions.contains_key(decision_id) {
                    continue;
                }
                match value_kind(decision) {
                    Some("chooseBehold") => {
                        self.choose_behold_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseCardForReplacement" | "chooseRevealCard") => {
                        self.choose_card_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    // CR 614.12: any number of objects a counted entry
                    // action (devour, amplify) sacrifices or reveals.
                    Some("chooseEntryObjects") => {
                        self.choose_entry_objects_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseUntappedLands") => {
                        self.choose_untapped_lands_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseBattlefieldCreature" | "chooseBattlefieldPermanent") => {
                        self.choose_battlefield_object_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseGraveyardCard") => {
                        self.choose_graveyard_card_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    // CR 614.1c `you may have`: whether the optional
                    // replacement applies; the rule's condition reads it.
                    Some("chooseWhether") => {
                        self.choose_whether_entry_decision(
                            card,
                            provider,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseOption") => {
                        self.choose_option_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseColor") => {
                        self.choose_color_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseBasicLandType") => {
                        self.choose_basic_land_type_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseCardName") => {
                        self.choose_card_name_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseCardType") => {
                        self.choose_card_type_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseEntryPlayer") => {
                        self.choose_player_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseEntryNumber") => {
                        self.choose_number_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseOpponentHand") => {
                        self.choose_opponent_hand_entry_decision(
                            card,
                            provider,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseCreatureType") => {
                        self.choose_creature_type_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    Some("chooseWhetherToPay") => {
                        self.choose_whether_to_pay_entry_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    // CR 614.1c, 614.12: the cost paid instead of entering;
                    // the rule's operations read whether it was paid.
                    Some("payEntryCost") => {
                        self.pay_entry_cost_decision(
                            card,
                            provider,
                            decision,
                            decision_id,
                            &mut decisions,
                        )?;
                    }
                    _ => {}
                }
            }
            if rule.get("condition").is_some()
                && !self
                    .checked_entry_condition_with_source(
                        &rule["condition"],
                        &card.controller,
                        &decisions,
                        card,
                    )
                    .map_err(permanent_presence_query::PresenceQueryError::into_engine_error)?
            {
                continue;
            }
            let definition_before_copy = replacement_copies_entering_object(&rule["replacement"])
                .then(|| card.definition.clone());
            self.apply_replacement_operations(
                card,
                &rule["replacement"],
                &decisions,
                Some(&mut *provider),
            )?;
            // CR 614.12, 707.9: once the object would enter as a copy, the
            // copied values decide which of its own entry replacements apply
            // (`enters with a counter for each color of mana spent to cast
            // it` counts the mana spent on this object). Its former ones no
            // longer exist, and a copied copy ability does not apply again.
            if let Some(before) = definition_before_copy
                && card.definition != before
            {
                replacement_rules = card
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        replacement_rule_supported(rule)
                            && !replacement_copies_entering_object(&rule["replacement"])
                    })
                    .cloned()
                    .collect();
            }
        }
        // Granted entry abilities are evaluated after intrinsic copy/type
        // replacements have established the object that would enter.
        self.apply_granted_riot_entry_choices(card, provider)?;
        self.apply_tribute_entry(card, provider)?;
        // CR 702.44a-b: only resolution of a cast permanent supplies its
        // mana-payment decisions. Reanimation and other non-stack entries
        // supply none. X is deliberately not used: repeated colors count once,
        // C not at all. CR 702.44d: each instance works separately.
        let sunburst_instances = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("sunburst")
            })
            .count();
        if sunburst_instances > 0 {
            let colors = mana_colors_spent_from_cast_decisions(initial_decisions);
            let counter = if has_card_type(&card.definition, "Creature") {
                "+1/+1"
            } else {
                "charge"
            };
            for _ in 0..sunburst_instances {
                if colors > 0 {
                    *card.counters.entry(counter.to_string()).or_default() += colors;
                }
            }
        }
        let graft_counters = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter(|rule| value_kind(&rule["ability"]) == Some("graft"))
            .filter_map(|rule| integer_value(&rule["ability"]["count"]))
            .sum::<i32>();
        if graft_counters > 0 {
            let count = graft_counters;
            *card.counters.entry("+1/+1".to_string()).or_default() += count;
        }
        let has_read_ahead = card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("readAhead")
        });
        let mut read_ahead_chapter = None;
        if has_read_ahead
            && !card.counters.contains_key("lore")
            && let Some(final_chapter) = saga_final_chapter(&card.definition)
        {
            let options = (1..=final_chapter)
                .map(|chapter| LegalAction {
                    id: format!("readAhead:{}:{chapter}", card.instance_id),
                    kind: ActionKind::ChooseResolution,
                    player_id: card.controller.clone(),
                    label: format!("Start on chapter {chapter}"),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "readAheadChapter".to_string(),
                        Value::from(chapter),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect::<Vec<_>>();
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!("readAhead:{}", card.instance_id),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: card.controller.clone(),
                    source_card: Some(card.clone()),
                    source_card_instance_id: Some(card.instance_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            let chapter = choice
                .decisions
                .get("readAheadChapter")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| (1..=final_chapter).contains(value))
                .ok_or_else(|| EngineError::new("invalid Read ahead chapter choice"))?;
            read_ahead_chapter = Some(chapter);
        }
        if type_line_contains(&card.definition.type_line, "Saga")
            && !card.counters.contains_key("lore")
        {
            self.mark_saga_entry_lore_pending(card, read_ahead_chapter);
        }
        Self::put_starting_loyalty(card, initial_decisions);
        // CR 310.4b: a battle enters with its printed defense.
        if has_card_type(&card.definition, "Battle")
            && !card.counters.contains_key("defense")
            && let Some(starting_defense) = card
                .definition
                .printed_rules()
                .iter()
                .filter_map(|rule| {
                    entering_counter_count(&rule["startingDefense"], initial_decisions)
                })
                .max()
        {
            card.counters
                .insert("defense".to_string(), starting_defense.max(0));
        }
        if card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("triggeredAbility")
                && value_kind(&rule["condition"]) == Some("sourceNeedsEcho")
        }) {
            card.flags.insert(ECHO_DUE_FLAG.to_string(), true);
        }
        if self
            .shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("controlledPermanentsEnterUntapped")
                    && matches_card_filter(&card.definition, &modifier["where"])
                    && self.event_player_reference_matches(
                        &modifier["player"],
                        source,
                        &card.controller,
                    )
            })
        {
            card.tapped = false;
        }
        Ok(())
    }
}

impl GameEngine {
    /// CR 306.5b: a planeswalker enters with loyalty counters equal to its
    /// printed loyalty, unless its entry already gave it loyalty.
    pub(in crate::engine) fn put_starting_loyalty(
        card: &mut CardInstance,
        initial_decisions: &BTreeMap<String, Value>,
    ) {
        if has_card_type(&card.definition, "Planeswalker")
            && !card.counters.contains_key("loyalty")
            && let Some(starting_loyalty) = card
                .definition
                .printed_rules()
                .iter()
                .filter_map(|rule| {
                    entering_counter_count(&rule["startingLoyalty"], initial_decisions)
                })
                .max()
        {
            // CR 702.150a: compleated lowers the entering loyalty.
            let reduction = entering_keywords::compleated_loyalty_reduction(
                &card.definition,
                initial_decisions,
            );
            card.counters.insert(
                "loyalty".to_string(),
                starting_loyalty.saturating_sub(reduction).max(0),
            );
        }
    }
}

/// A printed loyalty or defense as the permanent enters. A printed `X` is the
/// value chosen for the spell, and 0 when the card was not cast (CR 107.3).
fn entering_counter_count(
    printed: &Value,
    initial_decisions: &BTreeMap<String, Value>,
) -> Option<i32> {
    if value_kind(printed) == Some("printedX") {
        return Some(
            initial_decisions
                .get("xValue")
                .and_then(integer_value)
                .unwrap_or(0),
        );
    }
    integer_value(printed)
}

/// Whether entry replacement operations make the entering object a copy
/// (CR 707.9), directly or in a conditional branch.
fn replacement_copies_entering_object(operations: &Value) -> bool {
    operations
        .as_array()
        .into_iter()
        .flatten()
        .any(|operation| match value_kind(operation) {
            Some(
                "copyEnteringPermanent" | "copyEnteringGraveyardCard" | "copyEnteringEquipment",
            ) => true,
            Some("conditional") => {
                replacement_copies_entering_object(&operation["then"])
                    || replacement_copies_entering_object(&operation["else"])
            }
            _ => false,
        })
}
