//! Generic event model, cast family (docs/oracle-event-model.md).
//!
//! Casting a spell is one record: the caster, the spell's definition, its
//! cast decisions (source zone, X, modes), its targets and the caster's
//! per-turn spell history. A `spellCast` trigger event is a pattern of the
//! same shape: the subject relation (any spell, or the source spell itself
//! observed from the stack, CR 601.2i), the caster relation, a spell
//! predicate, and modifiers (per-turn ordinal over matching spells, origin
//! zone, turn relations, stored-choice relations). One matcher evaluates it.
use super::*;

/// The flag a cast spell keeps when it was cast during its caster's own main
/// phase (the Addendum timing, `If you cast this spell during your main
/// phase`).
pub(super) const CAST_DURING_MAIN_PHASE_FLAG: &str = "wasCastDuringMainPhase";

/// Every flag a spell records only because it was cast. A copy of a spell
/// copies the original's copiable values and choices (CR 707.10) but is not
/// cast, so none of these cast-history facts carry over to it.
pub(super) const CAST_HISTORY_FLAGS: [&str; 4] = [
    "wasCast",
    "wasCastFromHand",
    CAST_DURING_MAIN_PHASE_FLAG,
    off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG,
];

/// The prefix of the flag naming the player who cast a spell (CR 601.2a):
/// `castBy:PLAYER`. The permanent the spell becomes keeps it, so `you cast
/// it` reads the caster rather than the current controller.
const CASTER_FLAG_PREFIX: &str = "castBy:";

/// The cast-history flag recording that `player_id` cast the spell.
pub(super) fn caster_flag(player_id: &str) -> String {
    format!("{CASTER_FLAG_PREFIX}{player_id}")
}

/// Marks `flags` as those of a spell copy: the copy marker is set and every
/// cast-history flag inherited from the original is removed (CR 707.10).
pub(super) fn mark_spell_copy(flags: &mut BTreeMap<String, bool>) {
    flags.insert("isSpellCopy".to_string(), true);
    for flag in CAST_HISTORY_FLAGS {
        flags.remove(flag);
    }
    flags.retain(|flag, _| !flag.starts_with(CASTER_FLAG_PREFIX));
}

impl GameEngine {
    /// True while `player_id` is the active player in a main phase: a spell
    /// that player casts now is cast during their main phase.
    pub(super) fn casting_during_own_main_phase(&self, player_id: &str) -> bool {
        self.state.players[self.state.active_player].id == player_id
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            )
    }
}

/// One spell cast.
pub(super) struct CastEventRecord<'a> {
    pub caster: &'a str,
    /// The spell's owner (whose zone it was cast from, CR 400.3).
    pub owner: Option<&'a str>,
    pub spell: &'a CardDefinition,
    pub decisions: &'a BTreeMap<String, Value>,
    pub targets: &'a BTreeMap<String, TargetRef>,
}

/// How the pattern's spell relates to the observer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CastSubject {
    /// Any spell matching the predicate, observed by a permanent or card.
    AnySpell,
    /// The observer is the cast spell (`When you cast this spell`).
    SourceSpell,
}

pub(super) fn cast_subject(event: &Value) -> CastSubject {
    if event["sourceIsSelf"].as_bool() == Some(true) {
        CastSubject::SourceSpell
    } else {
        CastSubject::AnySpell
    }
}

pub(super) fn cast_target_alternative_supported(target: &Value) -> bool {
    match value_kind(target) {
        Some("self") => true,
        Some("player") => player_action_events::event_player_reference_supported(&target["player"]),
        Some("permanents") => {
            target.get("where").is_none_or(card_filter_supported)
                && target
                    .get("controller")
                    .is_none_or(player_action_events::event_player_reference_supported)
        }
        _ => false,
    }
}

/// The spell predicate of a cast event: a card filter of the spell's
/// definition, or the kicked status its cast record keeps (`a kicked spell`,
/// CR 702.33d), composed with `and`, `or` and `not`. A top-level kicked
/// status is the pattern's `kicked` record field instead; both read the one
/// kick record (`cast_decisions_kicked`).
pub(super) fn cast_spell_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(cast_spell_filter_supported)
        }),
        Some("not") => cast_spell_filter_supported(&filter["operand"]),
        Some("hasDesignation") => filter["designation"].as_str() == Some("kicked"),
        // `a spell you don't own` (CR 108.3): the owner the cast record
        // keeps, compared with a player the observer names.
        Some(OWNED_BY_ATOM) => {
            filter.as_object().is_some_and(|fields| {
                fields
                    .keys()
                    .all(|key| matches!(key.as_str(), "kind" | "player"))
            }) && cast_owner_reference_supported(&filter["player"])
        }
        // `a spell that shares a creature type with it` (CR 205.3): a share
        // with an anchor the observing source binds, prepared each time the
        // event is matched.
        Some(kind) if object_relation_eval::is_relation_kind(kind) => {
            described_object_anchor::static_spell_filter_supported(filter)
        }
        // `a creature spell with mana value equal to this creature's power`:
        // the source's amount is bound each time the event is matched
        // (`bind_source_relative_filter`), so the support check reads it as
        // the integer it becomes.
        Some("compare") if source_bound_operands::contains_source_operand(filter) => {
            card_filter_supported(
                &source_bound_operands::with_placeholder_bindings(&json!({ "where": filter }))["where"],
            )
        }
        _ => card_filter_supported(filter),
    }
}

/// The ownership atom of a spell predicate.
const OWNED_BY_ATOM: &str = "ownedBy";
/// An ownership atom already decided for one cast record and observer.
const CAST_OWNER_MATCH: &str = "castOwnerMatch";

/// The players an ownership atom of a cast event may name: players the
/// observer relates to (`you`, `an opponent`, any player).
fn cast_owner_reference_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("abilityController" | "eachPlayer") => true,
        Some("controllerOf") => matches!(
            value_kind(&reference["object"]),
            Some("self" | "abilitySource")
        ),
        Some("opponentsOf") => cast_owner_reference_supported(&reference["player"]),
        _ => false,
    }
}

/// Modifiers of a `spellCast` pattern beyond its historical fields.
pub(super) fn spell_cast_modifiers_supported(event: &Value) -> bool {
    event.get("fromOwnZone").is_none_or(Value::is_boolean)
        && event.get("fromZone").is_none_or(Value::is_string)
        && event.get("fromZoneNot").is_none_or(Value::is_string)
        && event
            .get("duringOpponentTurn")
            .is_none_or(Value::is_boolean)
        && event
            .get("duringControllerTurn")
            .is_none_or(Value::is_boolean)
        && event.get("duringCombat").is_none_or(Value::is_boolean)
        && event.get("targets").is_none_or(|targets| {
            targets["only"].is_boolean()
                // `only a single`: only with `only` (CR 115.1).
                && targets.get("single").is_none_or(|single| {
                    single.is_boolean() && (single == false || targets["only"] == true)
                })
                && targets["anyOf"].as_array().is_some_and(|alternatives| {
                    !alternatives.is_empty()
                        && alternatives.iter().all(cast_target_alternative_supported)
                })
        })
        && event.get("kicked").is_none_or(Value::is_boolean)
        && event.get("preparedOnly").is_none_or(Value::is_boolean)
        && event.get("fromStartingDeck").is_none_or(Value::is_boolean)
        && event.get("castChoice").is_none_or(|choice| {
            value_kind(choice) == Some("castChoice")
                && matches!(
                    choice["choice"].as_str(),
                    Some("teamwork" | "alternativeCost")
                )
                && cast_choice_flag(choice).is_some()
        })
}

/// Whether a cast record's decisions paid a kicker cost (CR 702.33d): the
/// casting-cost kick record (the single `kicked` choice, a paid cost of a
/// kicker list, or a positive multikicker count).
pub(super) fn cast_decisions_kicked(decisions: &BTreeMap<String, Value>) -> bool {
    super::casting_cost::KickRecord::of(decisions).count > 0
}

impl GameEngine {
    /// The spell predicate of a cast event as `source` observes it now: its
    /// source-relative comparison amounts read (`bind_source_relative_filter`)
    /// and its relation leaves prepared on the source (`a spell that shares
    /// a creature type with it`). `None` when a relation anchor cannot be
    /// bound: the event then matches no spell.
    fn cast_event_filter<'a>(
        &self,
        filter: &'a Value,
        source: &CardInstance,
    ) -> Option<std::borrow::Cow<'a, Value>> {
        let bound = self.bind_source_relative_filter(filter, source);
        if !object_relation_eval::filter_has_relation(&bound) {
            return Some(bound);
        }
        self.prepare_relations_for_source(&bound, Some(source))
            .map(std::borrow::Cow::Owned)
    }

    /// Whether one target of the cast spell is one of the alternatives.
    pub(super) fn cast_target_matches(
        &self,
        alternatives: &[Value],
        target: &TargetRef,
        observer: &CardInstance,
    ) -> bool {
        alternatives
            .iter()
            .any(|alternative| match (value_kind(alternative), target) {
                (Some("self"), TargetRef::Permanent { instance_id }) => {
                    *instance_id == observer.instance_id
                }
                (Some("player"), TargetRef::Player { player_id }) => {
                    self.event_player_reference_matches(&alternative["player"], observer, player_id)
                }
                (Some("permanents"), TargetRef::Permanent { instance_id }) => self
                    .permanent_position(instance_id)
                    .is_some_and(|(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        alternative.get("controller").is_none_or(|controller| {
                            self.event_player_reference_matches(
                                controller,
                                observer,
                                &permanent.controller,
                            )
                        }) && alternative.get("where").is_none_or(|filter| {
                            self.permanent_matches_effective_filter(permanent, filter)
                        })
                    }),
                _ => false,
            })
    }

    /// `that targets [only [a single]] …` on the cast record's targets
    /// (CR 115.1). `single` requires exactly one distinct target object,
    /// counting an object chosen for several target words once.
    fn cast_targets_match(
        &self,
        pattern: &Value,
        record: &CastEventRecord<'_>,
        observer: &CardInstance,
    ) -> bool {
        let Some(alternatives) = pattern["anyOf"].as_array() else {
            return false;
        };
        let mut targets = record.targets.values();
        if pattern["single"].as_bool() == Some(true) {
            let mut distinct = record.targets.values();
            let Some(first) = distinct.next() else {
                return false;
            };
            return distinct.all(|target| target == first)
                && self.cast_target_matches(alternatives, first, observer);
        }
        if pattern["only"].as_bool() == Some(true) {
            !record.targets.is_empty()
                && targets.all(|target| self.cast_target_matches(alternatives, target, observer))
        } else {
            targets.any(|target| self.cast_target_matches(alternatives, target, observer))
        }
    }

    /// A numeric characteristic of the spell on the stack, or `None` for a
    /// property the cast record does not hold.
    fn spell_numeric_property(record: &CastEventRecord<'_>, property: &Value) -> Option<i32> {
        if value_kind(&property["object"]) != Some("candidate") {
            return None;
        }
        match value_kind(property)? {
            // CR 202.3e: X in the mana cost is the announced value.
            "manaValueOf" => Some(mana_value_with_decisions(record.spell, record.decisions)),
            "powerOf" => record.spell.power.as_deref()?.trim().parse().ok(),
            "toughnessOf" => record.spell.toughness.as_deref()?.trim().parse().ok(),
            _ => None,
        }
    }

    /// The spell predicate on the cast record: numeric comparisons read the
    /// stack characteristics, every other atom the spell's definition.
    pub(super) fn cast_spell_matches(&self, filter: &Value, record: &CastEventRecord<'_>) -> bool {
        match value_kind(filter) {
            None if filter.is_null() => true,
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.cast_spell_matches(operand, record))
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.cast_spell_matches(operand, record))
            }),
            Some("not") => !self.cast_spell_matches(&filter["operand"], record),
            // CR 702.33d: the spell's own kick record.
            Some("hasDesignation") if filter["designation"].as_str() == Some("kicked") => {
                cast_decisions_kicked(record.decisions)
            }
            // An ownership atom decided against the record's owner
            // (`bind_cast_owner_atoms`); an undecided one matches nothing.
            Some(CAST_OWNER_MATCH) => filter["matches"].as_bool() == Some(true),
            Some(OWNED_BY_ATOM) => false,
            // A share prepared on the observer (`cast_event_filter`); an
            // unprepared relation matches no spell.
            Some(kind) if object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    runtime_object_filter::ObjectFilterView::Definition(
                        object_predicate::DefinitionView::new(record.spell),
                    ),
                ),
            Some("compare") if value_kind(&filter["left"]["object"]) == Some("candidate") => {
                let (Some(left), Some(right)) = (
                    Self::spell_numeric_property(record, &filter["left"]),
                    integer_value(&filter["right"]),
                ) else {
                    // A property the stack record does not hold (color
                    // count, …) keeps the definition evaluator.
                    return matches_card_filter(record.spell, filter);
                };
                let right = right as i32;
                match filter["operator"].as_str() {
                    Some("==") => left == right,
                    Some("<=") => left <= right,
                    Some(">=") => left >= right,
                    Some("<") => left < right,
                    Some(">") => left > right,
                    _ => false,
                }
            }
            _ => matches_card_filter(record.spell, filter),
        }
    }

    /// Decides each ownership atom of a spell predicate for one cast record
    /// as `source` observes it (CR 108.3): the spell's owner is the player
    /// whose zone it was cast from. A record without an owner owns nothing.
    fn bind_cast_owner_atoms(
        &self,
        filter: &Value,
        source: &CardInstance,
        owner: Option<&str>,
    ) -> Value {
        match filter {
            Value::Object(_) if value_kind(filter) == Some(OWNED_BY_ATOM) => {
                let matches = owner.is_some_and(|owner| {
                    self.event_player_reference_matches(&filter["player"], source, owner)
                });
                json!({ "kind": CAST_OWNER_MATCH, "matches": matches })
            }
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            self.bind_cast_owner_atoms(value, source, owner),
                        )
                    })
                    .collect(),
            ),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| self.bind_cast_owner_atoms(item, source, owner))
                    .collect(),
            ),
            _ => filter.clone(),
        }
    }

    /// The ordinal of this spell among the spells that satisfy `filter`
    /// (the spell itself is already logged) this turn, or this game when
    /// `whole_game` (`their first spell of the game`): the caster's own
    /// spells, or every player's when `caster` is `None`. The game's cast
    /// records are the same records the `spellCastOrdinal` atom reads.
    fn cast_ordinal(&self, caster: Option<&str>, filter: &Value, whole_game: bool) -> usize {
        self.state
            .events
            .iter()
            .filter(|recorded| {
                (whole_game || recorded.turn_number == self.state.turn_number)
                    && recorded.kind == "spellCast"
                    && caster.is_none_or(|caster| recorded.player_id.as_deref() == Some(caster))
                    && (filter.is_null() || spell_cast_event_matches_filter(recorded, filter))
            })
            .count()
    }

    /// The one matcher of the cast family for a `spellCast` pattern.
    pub(super) fn spell_cast_matches(
        &self,
        event: &Value,
        record: &CastEventRecord<'_>,
        source: &CardInstance,
        subject: CastSubject,
    ) -> bool {
        if value_kind(event) != Some("spellCast") || cast_subject(event) != subject {
            return false;
        }
        let spell = record.spell;
        let casting_player_id = record.caster;
        let cast_decisions = record.decisions;
        let cast_source_zone = cast_decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .unwrap_or("hand");
        let from_zone_matches = event["fromZone"]
            .as_str()
            .is_none_or(|from_zone| cast_source_zone == from_zone)
            && event["fromZoneNot"]
                .as_str()
                .is_none_or(|from_zone| cast_source_zone != from_zone);
        // The turn relation is read against the ability controller (CR 500.1):
        // `during your turn` / `during an opponent's turn`.
        let active_player_id = &self.state.players[self.state.active_player].id;
        let turn_matches = event["duringOpponentTurn"].as_bool() != Some(true)
            || *active_player_id != source.controller;
        let controller_turn_matches = event["duringControllerTurn"].as_bool() != Some(true)
            || *active_player_id == source.controller;
        // `during combat` (CR 506.1): the combat phase of any turn.
        let combat_matches = event["duringCombat"].as_bool() != Some(true)
            || super::condition_durations::in_combat_phase(&self.state.step);
        let own_zone_matches = event["fromOwnZone"].as_bool() != Some(true)
            || record.owner == Some(source.controller.as_str());
        // `your second spell each turn` counts the caster's spells; `the
        // fourth spell of a turn` (scope `turn`) every player's; `their
        // first spell of the game` (period `game`) the caster's spells of
        // the whole game.
        let whole_game = event["spellCastOrdinalPeriod"].as_str() == Some("game");
        let ordinal_matches = integer_value(&event["spellCastOrdinal"]).is_none_or(|ordinal| {
            let caster = (event["spellCastOrdinalScope"].as_str() != Some("turn"))
                .then_some(casting_player_id);
            self.cast_ordinal(caster, &event["where"], whole_game) == ordinal.max(0) as usize
        });
        // `another SPELL` (CR 109.2): the observer is not the cast card,
        // the newest stack object of this caster with this definition.
        let other_than_source = event["excludeSource"].as_bool() != Some(true)
            || self
                .state
                .stack
                .iter()
                .rev()
                .find(|object| {
                    object.controller == casting_player_id && object.card.definition.id == spell.id
                })
                .is_none_or(|object| object.card.instance_id != source.instance_id);
        // `from your starting deck`: a card the ability controller owns that
        // was not created during the game (conjured). A card another player
        // owns is from that player's deck, never from the controller's.
        let starting_deck_matches = event["fromStartingDeck"].as_bool().is_none_or(|expected| {
            let conjured = cast_decisions
                .get("conjured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let from_starting_deck = !conjured && record.owner == Some(source.controller.as_str());
            expected == from_starting_deck
        });
        let prepared_matches = event["preparedOnly"].as_bool() != Some(true)
            || cast_decisions
                .get("preparedSourceInstanceId")
                .and_then(Value::as_str)
                .is_some()
            || self
                .state
                .stack
                .iter()
                .rev()
                .find(|object| object.card.definition.id == spell.id)
                .is_some_and(|object| object.card.flags.get("prepared").copied().unwrap_or(false));
        let parity_matches =
            event["manaValueParityDecisionId"]
                .as_str()
                .is_none_or(|decision_id| {
                    stored_decision_value(&source.definition, decision_id).is_some_and(|parity| {
                        let value = mana_value_with_decisions(spell, cast_decisions);
                        parity.eq_ignore_ascii_case("even") == (value % 2 == 0)
                    })
                });
        let color_matches = event["colorDecisionId"].as_str().is_none_or(|decision_id| {
            stored_decision_value(&source.definition, decision_id)
                .and_then(|color| {
                    let upper = color.to_ascii_uppercase();
                    matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G")
                        .then_some(upper)
                        .or_else(|| color_name_to_symbol(color).map(ToOwned::to_owned))
                })
                .is_some_and(|color| card_color_symbols(spell).contains(&color))
        });
        let creature_type_matches =
            event["creatureTypeDecisionId"]
                .as_str()
                .is_none_or(|decision_id| {
                    Self::chosen_creature_type_matches(
                        source,
                        spell,
                        &json!({ "decisionId": decision_id }),
                    )
                });
        let single_target_matches = event["singleTarget"]
            .as_bool()
            .is_none_or(|required| !required || record.targets.len() == 1);
        let mana_symbol_matches = event["manaSymbol"].as_str().is_none_or(|required_symbol| {
            let count = parse_mana_symbols(&spell.mana_cost)
                .iter()
                .filter(|symbol| symbol.split('/').any(|part| part == required_symbol))
                .count();
            integer_value(&event["minimumManaSymbols"])
                .and_then(|minimum| usize::try_from(minimum).ok())
                .is_some_and(|minimum| count >= minimum)
        });
        let caster_matches = event["anyPlayer"].as_bool() == Some(true)
            || (event["opponentOfSourceController"].as_bool() == Some(true)
                && source.controller != casting_player_id)
            || (event["opponentOfSourceController"].as_bool() != Some(true)
                && event["anyPlayer"].as_bool() != Some(true)
                && source.controller == casting_player_id);
        let targets_match = event
            .get("targets")
            .is_none_or(|targets| self.cast_targets_match(targets, record, source));
        // CR 702.33d: `a kicked spell`.
        let kicked_matches =
            event["kicked"].as_bool() != Some(true) || cast_decisions_kicked(cast_decisions);
        // CR 601.2b-f: a casting choice the cast record keeps.
        let cast_choice_matches = event.get("castChoice").is_none_or(|choice| {
            cast_choice_flag(choice).is_some_and(|flag| {
                self.cast_choice_flags(spell, cast_decisions)
                    .contains(&flag)
            })
        });
        targets_match
            && kicked_matches
            && cast_choice_matches
            && own_zone_matches
            && from_zone_matches
            && turn_matches
            && controller_turn_matches
            && combat_matches
            && ordinal_matches
            && other_than_source
            && starting_deck_matches
            && prepared_matches
            && parity_matches
            && color_matches
            && creature_type_matches
            && single_target_matches
            && mana_symbol_matches
            && caster_matches
            // A comparison amount and a relation anchor relative to the
            // source are read now.
            && {
                let owned = self.bind_cast_owner_atoms(&event["where"], source, record.owner);
                self.cast_event_filter(&owned, source)
                    .is_some_and(|filter| self.cast_spell_matches(&filter, record))
            }
    }
}

/// The record flag of a promised gift (CR 702.174a).
const GIFT_FLAG: &str = "castChoice:gift";
/// The record flag of a paid teamwork cost (CR 702.194).
const TEAMWORK_FLAG: &str = "castChoice:teamwork";
/// The record flag of a spell cast with its escape permission (CR 702.138c).
const ESCAPE_FLAG: &str = "castChoice:escape";
/// The record flag of a bargained spell (CR 702.166b).
const BARGAIN_FLAG: &str = "castChoice:bargain";
/// The record flag of a spell cast with its foretell permission (CR
/// 702.143c-d).
const FORETELL_FLAG: &str = "castChoice:foretell";
/// The spell's optional additional cost was paid (CR 601.2b): the announced
/// `additionalCostMode`, or a waterbend cost's own decision.
const ADDITIONAL_COST_FLAG: &str = "castChoice:additionalCost";

/// CR 702.166b: a spell is bargained when its controller declared the
/// intention to pay its bargain cost: the optional additional cost of the
/// rule the bargain keyword expands to, announced as `pay`.
pub(super) fn bargain_declared(
    definition: &CardDefinition,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    // The bargain cost is the conditional additional cost of the bargain
    // rule itself: its own announcement decision must select its own
    // option. Another optional additional cost of the same spell (a paid
    // `you may pay 2 life`) is not the bargain cost.
    definition
        .printed_rules()
        .iter()
        .filter(|rule| rule["keywordProvenance"]["keyword"].as_str() == Some("bargain"))
        .flat_map(|rule| {
            rule["declaration"]["additionalCosts"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .any(|cost| optional_cost_announced(&cost["condition"], decisions))
}

/// A `castChoiceMade { spell: self }` the casting declaration of `card`
/// decides by the card's own rules, before the spell records any flag:
/// `bargain` is the announcement of the bargain rule's own optional cost
/// (`bargain_declared`). `None` for every other condition, which the shared
/// condition evaluator reads.
pub(super) fn declared_cast_choice_of_card(
    card: &CardDefinition,
    condition: &Value,
    decisions: &BTreeMap<String, Value>,
) -> Option<bool> {
    (value_kind(condition) == Some("castChoiceMade")
        && value_kind(&condition["spell"]) == Some("self")
        && condition["choice"].as_str() == Some("bargain"))
    .then(|| bargain_declared(card, decisions))
}

/// `selectionContains { selection: decisionResult(ID), value }`: the
/// announcement decision `ID` chose `value` (one mode or one of several).
fn optional_cost_announced(condition: &Value, decisions: &BTreeMap<String, Value>) -> bool {
    if value_kind(condition) != Some("selectionContains")
        || value_kind(&condition["selection"]) != Some("decisionResult")
    {
        return false;
    }
    let (Some(id), Some(option)) = (
        condition["selection"]["decisionId"].as_str(),
        condition["value"].as_str(),
    ) else {
        return false;
    };
    decisions.get(id).is_some_and(|chosen| {
        chosen.as_str() == Some(option)
            || chosen
                .as_array()
                .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some(option)))
    })
}

/// `castChoiceMade { spell: self, choice, mode?, manaCost? }`: `gift`,
/// `teamwork`, or `alternativeCost` with exactly one of a casting `mode`
/// and a printed `manaCost`.
pub(super) fn cast_choice_supported(condition: &Value) -> bool {
    value_kind(&condition["spell"]) == Some("self")
        && match condition["choice"].as_str() {
            Some("gift" | "teamwork" | "escape" | "bargain" | "foretell" | "additionalCost") => {
                condition.get("mode").is_none() && condition.get("manaCost").is_none()
            }
            Some("revealedCard" | "stateAsCast") => {
                state_condition_atoms::as_cast_choice_supported(condition)
            }
            Some("alternativeCost") => {
                condition["mode"].is_string() != condition["manaCost"].is_string()
                    && condition["manaCost"]
                        .as_str()
                        .is_none_or(|cost| !parse_mana_symbols(cost).is_empty())
            }
            _ => false,
        }
}

/// A mana cost as the multiset of its symbols, so that the printed
/// condition and the paid alternative cost compare by symbols.
fn mana_cost_key(cost: &str) -> String {
    let mut symbols = parse_mana_symbols(cost);
    symbols.sort();
    symbols.join(",")
}

/// The record flag a `castChoiceMade` condition asks for. A casting mode is
/// the follow-up flag the permanent already keeps
/// (`castWithAlternativeCost:MODE`).
pub(super) fn cast_choice_flag(condition: &Value) -> Option<String> {
    match condition["choice"].as_str()? {
        "gift" => Some(GIFT_FLAG.to_string()),
        "teamwork" => Some(TEAMWORK_FLAG.to_string()),
        "escape" => Some(ESCAPE_FLAG.to_string()),
        "bargain" => Some(BARGAIN_FLAG.to_string()),
        "foretell" => Some(FORETELL_FLAG.to_string()),
        "additionalCost" => Some(ADDITIONAL_COST_FLAG.to_string()),
        "revealedCard" | "stateAsCast" => Some(state_condition_atoms::as_cast_flag(
            &state_condition_atoms::as_cast_key(condition),
        )),
        "alternativeCost" => match condition["mode"].as_str() {
            Some(mode) => Some(format!("castWithAlternativeCost:{mode}")),
            None => condition["manaCost"]
                .as_str()
                .map(|cost| format!("castWithAlternativeManaCost:{}", mana_cost_key(cost))),
        },
        _ => None,
    }
}

impl GameEngine {
    /// The choices the cast decisions of a spell record (CR 601.2b-f), as
    /// the flags the permanent it becomes keeps: a promised gift, a paid
    /// teamwork cost, the casting mode and the mana cost of a paid
    /// alternative cost. A copy of the spell carries the same decisions
    /// (CR 707.10).
    pub(super) fn cast_choice_flags(
        &self,
        definition: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        let mut flags = Vec::new();
        if decisions.get("giftRecipient").is_some_and(Value::is_string) {
            flags.push(GIFT_FLAG.to_string());
        }
        if decisions.get("teamworkPaid").and_then(Value::as_bool) == Some(true) {
            flags.push(TEAMWORK_FLAG.to_string());
        }
        if decisions.get("useEscape").and_then(Value::as_bool) == Some(true) {
            flags.push(ESCAPE_FLAG.to_string());
        }
        if bargain_declared(definition, decisions) {
            flags.push(BARGAIN_FLAG.to_string());
        }
        if decisions.get("useForetell").and_then(Value::as_bool) == Some(true) {
            flags.push(FORETELL_FLAG.to_string());
        }
        if state_condition_atoms::additional_cost_announced(decisions)
            || decisions
                .iter()
                .any(|(id, paid)| id.starts_with("waterbendPaid:") && paid.as_bool() == Some(true))
        {
            flags.push(ADDITIONAL_COST_FLAG.to_string());
        }
        // The cast-time facts fixed as the spell became cast (CR 601.2i).
        flags.extend(state_condition_atoms::as_cast_flags(decisions));
        if decisions.get("useAlternativeCost").and_then(Value::as_bool) == Some(true) {
            if let Some(mode) = decisions.get("alternativeCostMode").and_then(Value::as_str) {
                flags.push(format!("castWithAlternativeCost:{mode}"));
            }
            if let Some(ability) = self.selected_alternative_cost(definition, decisions) {
                for cost in ability["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payMana"))
                {
                    if let Some(mana) = cost["manaCost"].as_str() {
                        flags.push(format!(
                            "castWithAlternativeManaCost:{}",
                            mana_cost_key(mana)
                        ));
                    }
                }
            }
        }
        flags
    }
}
