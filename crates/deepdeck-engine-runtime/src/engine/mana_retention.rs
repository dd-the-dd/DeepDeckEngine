//! Mana leaving the pools as steps and phases end (CR 500.4, 106.4).
//!
//! Each pool empties at the end of every step and phase, except the mana an
//! effect retains: a per-unit retention the producing effect stamped on the
//! mana (`you don't lose this mana as steps and phases end`, CR 106.4), a
//! firebending unit, a static or temporary retention of the player's unspent
//! mana of some types, or a conversion of the unspent mana (CR 106.4a).

use super::*;

/// The per-unit attribute of mana its producing effect retains until end of
/// turn (`Until end of turn, you don't lose this mana as steps and phases
/// end`). It restricts no use of the mana.
pub(super) const RETAINED_UNTIL_END_OF_TURN: &str = "retainedUntilEndOfTurn";

/// The per-unit attribute of mana retained until end of combat
/// (firebending, CR 702.189a: `Until end of combat, you don't lose this
/// mana as steps and phases end`): it survives the step ends inside the
/// combat phase only.
pub(super) const RETAINED_UNTIL_END_OF_COMBAT: &str = "retainedUntilEndOfCombat";

/// Whether a spend restriction carries only per-unit attributes and no use
/// restriction (no `kind`): such mana may pay for anything.
pub(super) fn unit_attributes_only(restriction: &Value) -> bool {
    restriction.get("kind").is_none()
}

/// Whether a produced mana unit's retention attribute is well formed, and
/// a restriction without a use carries only known unit attributes.
pub(super) fn unit_attributes_supported(restriction: &Value) -> bool {
    [RETAINED_UNTIL_END_OF_TURN, RETAINED_UNTIL_END_OF_COMBAT]
        .iter()
        .all(|field| {
            restriction
                .get(*field)
                .is_none_or(|retained| retained.as_bool() == Some(true))
        })
        && (!unit_attributes_only(restriction)
            || restriction.as_object().is_some_and(|fields| {
                !fields.is_empty()
                    && fields.keys().all(|field| {
                        matches!(
                            field.as_str(),
                            RETAINED_UNTIL_END_OF_TURN
                                | RETAINED_UNTIL_END_OF_COMBAT
                                | "producedBySnowSource"
                                | super::mana_provenance::PRODUCED_BY_SUBTYPES
                                | "cantBeCountered"
                                | CANT_BE_COUNTERED_SPELLS
                                | SPENT_ON_SPELL_GAINS
                                | super::mana_provenance::SPENT_ON_SPELL_TRIGGER
                        )
                    })
            }))
        && restriction
            .get(SPENT_ON_SPELL_GAINS)
            .is_none_or(spent_on_spell_gains_supported)
        && restriction
            .get(super::mana_provenance::SPENT_ON_SPELL_TRIGGER)
            .is_none_or(super::mana_provenance::spent_on_spell_trigger_supported)
        && restriction
            .get(CANT_BE_COUNTERED_SPELLS)
            .is_none_or(|spells| {
                restriction["cantBeCountered"].as_bool() == Some(true)
                    && card_filter_supported(spells)
            })
}

/// The spells a unit makes uncounterable when it pays for them (`If that
/// mana is spent on SPELLS, that spell can't be countered`, CR 106.6):
/// absent, every spell the unit pays for.
pub(super) const CANT_BE_COUNTERED_SPELLS: &str = "cantBeCounteredSpells";

/// The keywords a unit grants the spell it pays for (`If [any of] that mana
/// is spent on SPELLS, it gains KEYWORDS until end of turn`, CR 106.6,
/// 611.2a): `{spells, keywords, duration: untilEndOfTurn}`.
pub(super) const SPENT_ON_SPELL_GAINS: &str = "spentOnSpellGains";

fn spent_on_spell_gains_supported(gains: &Value) -> bool {
    gains.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| matches!(key.as_str(), "spells" | "keywords" | "duration"))
    }) && !gains["spells"].is_null()
        && card_filter_supported(&gains["spells"])
        && gains["duration"].as_str() == Some("untilEndOfTurn")
        && gains["keywords"]
            .as_array()
            .is_some_and(|keywords| !keywords.is_empty() && keywords.iter().all(Value::is_string))
}

/// The keywords a unit with these attributes grants `spending_card` until
/// end of turn when it pays for that spell (none when the spell does not
/// match the rider's spells).
pub(super) fn spent_on_spell_keywords(
    restriction: &Value,
    spending_card: Option<&CardDefinition>,
) -> Vec<String> {
    let Some(gains) = restriction.get(SPENT_ON_SPELL_GAINS) else {
        return Vec::new();
    };
    if !spending_card.is_some_and(|card| matches_card_filter(card, &gains["spells"])) {
        return Vec::new();
    }
    gains["keywords"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

/// Whether a unit with these attributes, spent on `spending_card`, makes
/// that spell uncounterable (CR 701.6).
pub(super) fn makes_spell_uncounterable(
    restriction: &Value,
    spending_card: Option<&CardDefinition>,
) -> bool {
    restriction["cantBeCountered"].as_bool() == Some(true)
        && restriction
            .get(CANT_BE_COUNTERED_SPELLS)
            .is_none_or(|spells| {
                spending_card.is_some_and(|card| matches_card_filter(card, spells))
            })
}

/// Whether the step that begins next is still inside the combat phase
/// (CR 506.1): the combat steps after its beginning step.
fn combat_continues_into(next_step: &GameStep) -> bool {
    matches!(
        next_step,
        GameStep::DeclareAttackers | GameStep::DeclareBlockers | GameStep::CombatDamage
    )
}

/// Whether the unit survives the end of `ending_step` into `next_step`: an
/// `until end of turn` retention lasts through every step of the turn and
/// ends with the cleanup step, when that effect ends (CR 514.2); an `until
/// end of combat` retention lasts while the next step is still a combat step
/// (CR 506.1, 511.3).
fn unit_retained_past(mana: &FloatingMana, ending_step: &GameStep, next_step: &GameStep) -> bool {
    let Some(restriction) = mana.spend_restriction.as_ref() else {
        return false;
    };
    (*ending_step != GameStep::Cleanup
        && restriction[RETAINED_UNTIL_END_OF_TURN].as_bool() == Some(true))
        || (combat_continues_into(next_step)
            && restriction[RETAINED_UNTIL_END_OF_COMBAT].as_bool() == Some(true))
}

impl GameEngine {
    /// Empties every pool as the current step or phase ends (the game then
    /// proceeds to `next_step`), keeping the retained mana and converting the
    /// mana a static ability converts.
    pub(super) fn empty_mana_pools_as_step_ends(&mut self, next_step: &GameStep) {
        let ending_step = self.state.step.clone();
        // Every active static modifier, read through the one collector:
        // printed statics whose condition holds, statics of other zones of
        // function and the continuous effects a resolved ability created
        // (`Until end of turn, you don't lose unspent red mana`, CR 611.2a).
        // Each applies to its own player population.
        let static_modifiers = self.battlefield_static_modifiers();
        let mut mana_conversions = BTreeMap::<String, String>::new();
        let mut mana_retentions = BTreeMap::<String, BTreeSet<String>>::new();
        for player in &self.state.players {
            for (source, modifier) in &static_modifiers {
                if !matches!(
                    value_kind(modifier),
                    Some("convertUnspentMana" | "retainUnspentMana")
                ) || !self.static_population_includes(source, &modifier["player"], &player.id)
                {
                    continue;
                }
                if value_kind(modifier) == Some("convertUnspentMana") {
                    if let Some(symbol) = modifier["to"].as_str() {
                        mana_conversions.insert(player.id.clone(), symbol.to_string());
                    }
                    continue;
                }
                mana_retentions
                    .entry(player.id.clone())
                    .or_default()
                    .extend(
                        modifier["symbols"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string),
                    );
            }
        }
        for modifier in &self.state.rule_modifiers {
            if value_kind(modifier) != Some("retainUnspentMana")
                || modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_some_and(|turn| turn < u64::from(self.state.turn_number))
            {
                continue;
            }
            let Some(player_id) = modifier["playerId"].as_str() else {
                continue;
            };
            for symbol in modifier["symbols"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                mana_retentions
                    .entry(player_id.to_string())
                    .or_default()
                    .insert(symbol.to_string());
            }
        }
        for player in &mut self.state.players {
            let conversion = mana_conversions.get(&player.id);
            let retained_symbols = mana_retentions.get(&player.id);
            let mut retained_mana = Vec::new();
            for mut mana in std::mem::take(&mut player.mana_pool) {
                let independently_retained =
                    mana.spend_restriction.as_ref().is_some_and(|restriction| {
                        value_kind(restriction) == Some("firebendingMana")
                            && restriction["expiresAfterTurn"]
                                .as_u64()
                                .is_some_and(|turn| turn >= u64::from(self.state.turn_number))
                    }) || unit_retained_past(&mana, &ending_step, next_step);
                if independently_retained {
                    retained_mana.push(mana);
                } else if retained_symbols.is_some_and(|symbols| symbols.contains(&mana.symbol)) {
                    retained_mana.push(mana);
                } else if let Some(symbol) = conversion {
                    mana.symbol = symbol.clone();
                    mana.spend_restriction = None;
                    retained_mana.push(mana);
                }
            }
            player.mana_pool = retained_mana;
        }
    }
}
