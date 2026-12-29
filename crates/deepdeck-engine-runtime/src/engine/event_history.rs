//! Event history: the one evaluator of `countEvents`, `countEventsThisTurn`
//! and `countEventsPreviousTurn` over the recorded game events. It replaces
//! the named history recipes (`scriedOrSurveilledThisTurn`,
//! `opponentSearchedLibraryThisTurn`, ...) with one typed pattern:
//!
//! ```text
//! { kind:     countEvents | countEventsThisTurn | countEventsPreviousTurn,
//!   event:    KIND | [KIND, ...]          recorded event kinds
//!   player?:  PlayerRelation              the event's player belongs to it
//!   relation?: controller | owner         which recorded player `player` reads
//!   where?:   card filter                 the event object's characteristics
//!   fromZone?: zone                       the recorded origin zone
//!   object?:  { kind: self }              the event object is the source,
//!             | target reference          or the one permanent a singular
//!                                         target reference resolves to
//!                                         during resolution
//!   excludeObject?: { kind: self }        the event object is not the
//!                                         source's current object: records
//!                                         of the same card before that
//!                                         object began (its own cast record,
//!                                         else its latest battlefield entry)
//!                                         belong to earlier objects and
//!                                         count (CR 400.7)
//!   detail?:  { FIELD: scalar, ... }      exact recorded detail values; a
//!                                         FIELD starting with `/` is a JSON
//!                                         pointer into the detail
//!   relatedPlayers?: { FIELD: PlayerRelation }  detail fields naming players
//!   measure?: events | amount | count | cards | power | manaValue
//!   aggregate?: total | greatestPerPlayer
//!   since?:   KIND                        this turn's records after the
//!                                         latest record of KIND (`this
//!                                         combat`: `combatPhaseStarted`) }
//! ```
//!
//! `measure: power` sums the power an attacker had as it was declared;
//! `measure: manaValue` sums the mana value each spell had as it was cast.
//!
//! Damage that made a player lose life (CR 120.3a) is a `lifeLost` event of
//! the lost amount: its record is the `damageDealt` one, whose `lifeLost`
//! detail is zero for infect (CR 120.3b). A pattern naming both kinds counts
//! that record once, as damage.
//!
//! `spellCastOrdinal { spell: triggeringSpell | self, ordinal, where?,
//! period? }` is the position of the observed spell (or the source's own
//! spell) among its caster's spells of `where` this turn (`period: game`:
//! this game), counted on the cast records up to its own (CR 601.2i).
//!
//! Soundness (no silent match): an unknown field value, an unevaluable
//! filter or an unresolvable player makes the count `None` (the condition is
//! false and the support check refuses the shape), never "every event". A
//! `player` relation is always resolved; it is never read as the controller.
//!
//! The `player` relation reads the event's player (the controller of a
//! departing permanent: Revolt's `a permanent you controlled left the
//! battlefield`), or, with `relation: "owner"`, a departing card's recorded
//! owner (`put into your graveyard`, CR 404.2). A relation counts the events
//! of players who have since lost the game.
//!
//! A recorded type line is read as words and phrases (`Time Lord`,
//! `Assembly-Worker`), and a departure's creature status is its last-known
//! one (`wasCreature`, CR 603.10a: an animated land that dies is a creature
//! that died).
//!
//! The previous turn of the first turn does not exist: its count is zero.
//!
//! `measure: cards` with a filter counts the cards of each arrival record
//! that satisfy it, read on the type lines the record captured (a token is
//! never a card).
use super::*;

/// Departures, which record the card's owner.
const OWNED_EVENTS: &[&str] = &["permanentDied", "permanentLeftBattlefield"];

/// The life a player lost to the recorded damage (CR 120.3a): `None` for any
/// other record and for damage that took no life (infect, CR 120.3b).
pub(super) fn life_lost_to_damage(event: &GameEvent) -> Option<i32> {
    (event.kind == "damageDealt")
        .then(|| integer_value(&event.detail["lifeLost"]))
        .flatten()
        .filter(|lost| *lost > 0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryScope {
    WholeGame,
    ThisTurn,
    PreviousTurn,
}

fn history_scope(expression: &Value) -> Option<HistoryScope> {
    match value_kind(expression) {
        Some("countEvents") => Some(HistoryScope::WholeGame),
        Some("countEventsThisTurn") => Some(HistoryScope::ThisTurn),
        Some("countEventsPreviousTurn") => Some(HistoryScope::PreviousTurn),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryMeasure {
    Events,
    Amount,
    Count,
    Cards,
    /// The power an attacker had as it was declared (CR 508.1).
    Power,
    /// The mana value a spell had as it was cast (CR 202.3e).
    ManaValue,
}

fn history_measure(expression: &Value) -> Option<HistoryMeasure> {
    match expression.get("measure") {
        None => Some(HistoryMeasure::Events),
        Some(measure) => match measure.as_str()? {
            "events" => Some(HistoryMeasure::Events),
            "amount" => Some(HistoryMeasure::Amount),
            "count" => Some(HistoryMeasure::Count),
            "cards" => Some(HistoryMeasure::Cards),
            "power" => Some(HistoryMeasure::Power),
            "manaValue" => Some(HistoryMeasure::ManaValue),
            _ => None,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryAggregate {
    Total,
    GreatestPerPlayer,
}

fn history_aggregate(expression: &Value) -> Option<HistoryAggregate> {
    match expression.get("aggregate") {
        None => Some(HistoryAggregate::Total),
        Some(aggregate) => match aggregate.as_str()? {
            "total" => Some(HistoryAggregate::Total),
            "greatestPerPlayer" => Some(HistoryAggregate::GreatestPerPlayer),
            _ => None,
        },
    }
}

fn event_kinds(expression: &Value) -> Option<Vec<&str>> {
    match &expression["event"] {
        Value::String(kind) => Some(vec![kind.as_str()]),
        Value::Array(kinds) if !kinds.is_empty() => kinds.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

/// A player relation over event players, resolved for one evaluation.
#[derive(Clone, PartialEq, Eq)]
enum EventPlayers {
    /// Any player (the event must name one).
    Every,
    Is(String),
    /// Every player other than this one (`opponentsOf`, `playersExcept`).
    IsNot(String),
}

impl EventPlayers {
    fn contains(&self, player_id: Option<&str>) -> bool {
        let Some(player_id) = player_id else {
            return false;
        };
        match self {
            Self::Every => true,
            Self::Is(expected) => player_id == expected,
            Self::IsNot(excluded) => player_id != excluded,
        }
    }
}

fn player_relation_supported(relation: &Value) -> bool {
    match value_kind(relation) {
        Some("eachPlayer") => true,
        Some("opponentsOf" | "playersExcept") => {
            singular_player_reference_supported(&relation["player"])
        }
        _ => singular_player_reference_supported(relation),
    }
}

/// Which recorded player the `player` relation reads: the event's player, or
/// (`relation: "owner"`, departures only) the departing card's owner.
fn relation_supported(expression: &Value, kinds: &[&str]) -> bool {
    match expression.get("relation") {
        None => true,
        Some(relation) => match relation.as_str() {
            Some("controller") => true,
            Some("owner") => {
                expression.get("player").is_some()
                    && kinds.iter().all(|kind| OWNED_EVENTS.contains(kind))
            }
            _ => false,
        },
    }
}

fn resolve_player_relation(
    relation: &Value,
    resolve: &dyn Fn(&Value) -> Option<String>,
) -> Option<EventPlayers> {
    match value_kind(relation) {
        Some("eachPlayer") => Some(EventPlayers::Every),
        Some("opponentsOf" | "playersExcept") => {
            resolve(&relation["player"]).map(EventPlayers::IsNot)
        }
        _ => resolve(relation).map(EventPlayers::Is),
    }
}

fn scalar_detail_supported(detail: &Value) -> bool {
    detail.as_object().is_some_and(|fields| {
        fields
            .values()
            .all(|value| value.is_boolean() || value.is_string() || value.is_number())
    })
}

/// A card filter evaluable on an event object: printed characteristics only
/// (the object may have left the zone it was in).
fn event_filter_supported(filter: &Value) -> bool {
    filter.is_null()
        || (card_filter_supported(filter)
            && object_predicate::try_map_predicate_leaves(filter, 0, &mut |leaf| {
                if object_predicate::definition_atom_supported(leaf) {
                    Ok(leaf.clone())
                } else {
                    Err(EngineError::new("not a definition atom"))
                }
            })
            .is_ok())
}

/// The shapes the engine evaluates. Anything else is refused at the
/// executable-rule boundary instead of being counted loosely.
pub(super) fn event_history_supported(expression: &Value) -> bool {
    history_scope(expression).is_some()
        && event_kinds(expression).is_some_and(|kinds| relation_supported(expression, &kinds))
        && history_measure(expression).is_some_and(|measure| {
            event_kinds(expression).is_some_and(|kinds| measure_recorded(measure, &kinds))
        })
        && history_aggregate(expression).is_some()
        && expression
            .get("player")
            .is_none_or(|relation| player_relation_supported(relation))
        && expression.get("where").is_none_or(event_filter_supported)
        && expression.get("fromZone").is_none_or(Value::is_string)
        && expression.get("object").is_none_or(|object| {
            matches!(value_kind(object), Some("self" | "abilitySource"))
                || target_reference_supported(object)
        })
        && expression
            .get("excludeObject")
            .is_none_or(|object| matches!(value_kind(object), Some("self" | "abilitySource")))
        // `dealt damage by SOURCE` (CR 120.2): a damage record whose source
        // is the ability's source.
        && expression.get("damageSource").is_none_or(|object| {
            matches!(value_kind(object), Some("self" | "abilitySource"))
                && event_kinds(expression).is_some_and(|kinds| kinds == ["damageDealt"])
        })
        && expression.get("detail").is_none_or(scalar_detail_supported)
        && expression.get("since").is_none_or(|since| {
            since.is_string() && history_scope(expression) == Some(HistoryScope::ThisTurn)
        })
        && expression.get("relatedPlayers").is_none_or(|related| {
            related.as_object().is_some_and(|fields| {
                fields
                    .values()
                    .all(|relation| player_relation_supported(relation))
            })
        })
}

/// Events whose recorded detail keeps the power an object had then: an
/// attacker's power as it was declared (CR 508.1).
const POWER_RECORDING_EVENTS: &[&str] = &["attackerDeclared"];

/// Whether every event of the pattern records what `measure` reads. A
/// measure an event does not record is refused, never read as zero.
fn measure_recorded(measure: HistoryMeasure, kinds: &[&str]) -> bool {
    match measure {
        HistoryMeasure::Power => kinds
            .iter()
            .all(|kind| POWER_RECORDING_EVENTS.contains(kind)),
        // CR 601.2i: only a cast records the mana value the spell had.
        HistoryMeasure::ManaValue => kinds.iter().all(|kind| *kind == "spellCast"),
        _ => true,
    }
}

/// The recorded detail value a pattern field names: a top-level field, or a
/// JSON pointer (`/decisions/useWarp`) into the recorded detail.
fn recorded_detail<'a>(detail: &'a Value, field: &str) -> Option<&'a Value> {
    if field.starts_with('/') {
        detail.pointer(field)
    } else {
        detail.get(field)
    }
}

/// The detail of one graveyard arrival: the card identities and, for each
/// card, the type line and token status it had as it arrived, so that a
/// later count reads them even after a token ceased to exist.
#[cfg(test)]
pub(super) fn graveyard_arrival_detail(cards: &[CardInstance]) -> Value {
    graveyard_arrival_detail_from(cards, None)
}

/// The detail of one graveyard arrival from a known origin zone (CR 400.1).
/// A zone-history reader distinguishes a batch arriving from the battlefield
/// from cards milled, discarded or put there from the stack; an arrival
/// whose origin the recorder did not know carries no `from` field.
pub(super) fn graveyard_arrival_detail_from(cards: &[CardInstance], from: Option<&str>) -> Value {
    let mut detail = json!({
        "cardIds": cards
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>(),
        "cards": cards
            .iter()
            .map(|card| json!({
                "id": card.instance_id,
                "typeLine": card.definition.type_line,
                "isToken": card.definition.is_token,
            }))
            .collect::<Vec<_>>(),
    });
    if let Some(from) = from {
        detail["from"] = Value::String(from.to_string());
    }
    detail
}

/// Lowercased words of a type line or a type phrase; a dash between types
/// and subtypes is its own word, a hyphen inside a subtype is kept.
fn phrase_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|character: char| character == ',' || character == '.'))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The phrase as consecutive words of the type line (`Time Lord`, never the
/// `Assembly` of `Assembly-Worker`).
fn type_line_contains_phrase(type_line: &str, phrase: &str) -> bool {
    let line = phrase_words(type_line);
    let wanted = phrase_words(phrase);
    !wanted.is_empty()
        && line
            .windows(wanted.len())
            .any(|window| window == wanted.as_slice())
}

/// The type line an event recorded for its object (CR 603.10a last-known
/// type), evaluated for type atoms only; `was_creature` is the recorded
/// last-known creature status, when the event has one. `None` for any other
/// atom.
pub(super) fn type_line_filter(
    type_line: &str,
    was_creature: Option<bool>,
    is_token: Option<bool>,
    filter: &Value,
) -> Option<bool> {
    match value_kind(filter) {
        None if filter.is_null() => Some(true),
        Some("cardTypeContains")
            if filter["value"]
                .as_str()
                .is_some_and(|value| value.eq_ignore_ascii_case("Creature"))
                && was_creature.is_some() =>
        {
            was_creature
        }
        Some("cardTypeContains" | "typeLineContains") => Some(type_line_contains_phrase(
            type_line,
            filter["value"].as_str()?,
        )),
        Some("subtypeContains") => {
            let subtypes = split_type_line(type_line).map_or("", |(_, subtypes)| subtypes);
            Some(type_line_contains_phrase(
                subtypes,
                filter["value"].as_str()?,
            ))
        }
        Some("isLegendary") => Some(type_line_contains(type_line, "Legendary")),
        Some("isBasic") => Some(type_line_contains(type_line, "Basic")),
        Some("isToken") => is_token,
        // CR 110.4b: a card with a permanent card type; a token is no card.
        Some("isPermanentCard") => Some(
            !is_token?
                && [
                    "Artifact",
                    "Battle",
                    "Creature",
                    "Enchantment",
                    "Land",
                    "Planeswalker",
                ]
                .iter()
                .any(|card_type| type_line_contains_phrase(type_line, card_type)),
        ),
        Some("not") => type_line_filter(type_line, was_creature, is_token, &filter["operand"])
            .map(|value| !value),
        Some("and") => {
            let mut all = true;
            for operand in filter["operands"].as_array()? {
                all &= type_line_filter(type_line, was_creature, is_token, operand)?;
            }
            Some(all)
        }
        Some("or") => {
            let mut any = false;
            for operand in filter["operands"].as_array()? {
                any |= type_line_filter(type_line, was_creature, is_token, operand)?;
            }
            Some(any)
        }
        _ => None,
    }
}

/// The filter of a damage record that keeps its source's characteristics as
/// it dealt the damage (CR 603.10a): card types and subtypes read the
/// recorded effective types, `isCommander` the recorded status, other type
/// atoms the recorded type line, composed by the same boolean atoms. `None`
/// for any atom the record cannot answer.
fn recorded_source_filter(
    type_line: &str,
    commander: bool,
    types: &Value,
    filter: &Value,
) -> Option<bool> {
    match value_kind(filter) {
        Some("isCommander") => Some(commander),
        Some("not") => recorded_source_filter(type_line, commander, types, &filter["operand"])
            .map(|value| !value),
        Some("and") => {
            let mut all = true;
            for operand in filter["operands"].as_array()? {
                all &= recorded_source_filter(type_line, commander, types, operand)?;
            }
            Some(all)
        }
        Some("or") => {
            let mut any = false;
            for operand in filter["operands"].as_array()? {
                any |= recorded_source_filter(type_line, commander, types, operand)?;
            }
            Some(any)
        }
        Some("cardTypeContains" | "subtypeContains") => {
            super::object_snapshot::type_record_atom(types, filter)
        }
        _ => type_line_filter(type_line, None, None, filter),
    }
}

impl GameEngine {
    fn event_object_definition(&self, instance_id: &str) -> Option<&CardDefinition> {
        if let Some((player_index, card_index)) = self.permanent_position(instance_id) {
            return Some(&self.state.players[player_index].battlefield[card_index].definition);
        }
        self.card_outside_battlefield(instance_id)
            .map(|card| &*card.definition)
            .or_else(|| {
                self.state
                    .stack
                    .iter()
                    .find(|object| object.card.instance_id == instance_id)
                    .map(|object| &*object.card.definition)
            })
    }

    /// The event object's filter: its recorded type line when the filter
    /// reads only type atoms, else the printed card it identifies. `None`
    /// when neither can answer.
    fn event_object_matches(&self, event: &GameEvent, filter: &Value) -> Option<bool> {
        self.event_object_matches_with(event, filter, None)
    }

    /// `event_object_matches`, where `resolving` is the stack object being
    /// resolved: it has left the stack while its effects run, so a record of
    /// its card reads it here (an earlier cast of the same card, CR 400.7).
    fn event_object_matches_with(
        &self,
        event: &GameEvent,
        filter: &Value,
        resolving: Option<&CardInstance>,
    ) -> Option<bool> {
        if filter.is_null() {
            return Some(true);
        }
        if let Some(type_line) = event.detail["typeLine"].as_str()
            && let Some(commander) = event.detail["sourceIsCommander"].as_bool()
        {
            // A damage record: its source's characteristics as it dealt the
            // damage. The record has no object to fall back on.
            return recorded_source_filter(
                type_line,
                commander,
                &event.detail["sourceTypes"],
                filter,
            );
        }
        if let Some(type_line) = event.detail["typeLine"].as_str()
            && let Some(matched) = type_line_filter(
                type_line,
                event.detail["wasCreature"].as_bool(),
                event.detail["wasToken"].as_bool(),
                filter,
            )
        {
            return Some(matched);
        }
        let instance_id = event.card_instance_id.as_deref()?;
        let definition = self.event_object_definition(instance_id).or_else(|| {
            resolving
                .filter(|card| card.instance_id == instance_id)
                .map(|card| &*card.definition)
        })?;
        Some(matches_card_filter(definition, filter))
    }

    /// The cards of one arrival record that satisfy `filter` (a token is
    /// never a card): the captured type line of each card, else its card.
    /// `None` when a card can be read neither way.
    fn arrival_cards_matching(&self, event: &GameEvent, filter: &Value) -> Option<i32> {
        let mut matched = 0_i32;
        for card_id in event.detail["cardIds"].as_array()? {
            let card_id = card_id.as_str()?;
            let captured = event.detail["cards"].as_array().and_then(|cards| {
                cards
                    .iter()
                    .find(|card| card["id"].as_str() == Some(card_id))
            });
            let matches = match captured {
                Some(card) if card["isToken"].as_bool()? => false,
                Some(card) => {
                    match type_line_filter(card["typeLine"].as_str()?, None, Some(false), filter) {
                        Some(matches) => matches,
                        None => matches_card_filter(self.event_object_definition(card_id)?, filter),
                    }
                }
                None => matches_card_filter(self.event_object_definition(card_id)?, filter),
            };
            if matches {
                matched = matched.saturating_add(1);
            }
        }
        Some(matched)
    }

    /// The per-event value of the measure; `None` when the event lacks the
    /// recorded quantity the measure reads.
    fn event_measure(event: &GameEvent, measure: HistoryMeasure) -> Option<i32> {
        match measure {
            HistoryMeasure::Events => Some(1),
            HistoryMeasure::Amount => {
                integer_value(&event.detail["amount"]).map(|value| value.max(0))
            }
            HistoryMeasure::Count => {
                integer_value(&event.detail["count"]).map(|value| value.max(0))
            }
            HistoryMeasure::Cards => event.detail["cardIds"]
                .as_array()
                .and_then(|cards| i32::try_from(cards.len()).ok()),
            HistoryMeasure::Power => {
                integer_value(&event.detail["power"]).map(|value| value.max(0))
            }
            HistoryMeasure::ManaValue => {
                integer_value(&event.detail["manaValue"]).map(|value| value.max(0))
            }
        }
    }

    /// Counts the recorded events of the pattern. `resolve` resolves one
    /// singular player reference of the evaluation context; `source` is the
    /// instance of the ability's source for `object: self`;
    /// `resolve_object` resolves any other singular object reference to its
    /// permanent instance (none outside a resolving stack object).
    fn count_event_history(
        &self,
        expression: &Value,
        source: Option<&str>,
        source_since: Option<usize>,
        resolving: Option<&CardInstance>,
        resolve: &dyn Fn(&Value) -> Option<String>,
        resolve_object: &dyn Fn(&Value) -> Option<String>,
    ) -> Option<i32> {
        let scope = history_scope(expression)?;
        let kinds = event_kinds(expression)?;
        let measure = history_measure(expression)?;
        let aggregate = history_aggregate(expression)?;
        let turn = match scope {
            HistoryScope::WholeGame => None,
            HistoryScope::ThisTurn => Some(self.state.turn_number),
            HistoryScope::PreviousTurn => match self.state.turn_number.checked_sub(1) {
                Some(previous) => Some(previous),
                None => return Some(0),
            },
        };
        let players = match expression.get("player") {
            None => None,
            Some(relation) => Some(resolve_player_relation(relation, resolve)?),
        };
        let owned = expression["relation"].as_str() == Some("owner");
        let related = match expression.get("relatedPlayers") {
            None => Vec::new(),
            Some(related) => related
                .as_object()?
                .iter()
                .map(|(field, relation)| {
                    resolve_player_relation(relation, resolve)
                        .map(|players| (field.as_str(), players))
                })
                .collect::<Option<Vec<_>>>()?,
        };
        let object = match expression.get("object") {
            None => None,
            Some(object) if matches!(value_kind(object), Some("self" | "abilitySource")) => {
                Some(source?.to_string())
            }
            Some(object) => Some(resolve_object(object)?),
        };
        let excluded = match expression.get("excludeObject") {
            None => None,
            Some(_) => Some(source?),
        };
        let damage_source = match expression.get("damageSource") {
            None => None,
            Some(_) => Some(source?),
        };
        let filter = expression.get("where").unwrap_or(&Value::Null);
        let detail = expression.get("detail").and_then(Value::as_object);
        let from_zone = expression.get("fromZone").and_then(Value::as_str);
        // `since`: only the records after the latest record of that kind
        // this turn; without one, no window has begun and nothing counts.
        let since = match expression.get("since") {
            None => None,
            Some(kind) => {
                let kind = kind.as_str()?;
                match self.state.events.iter().rev().find(|event| {
                    turn.is_none_or(|turn| event.turn_number == turn) && event.kind == kind
                }) {
                    Some(event) => Some(event.sequence),
                    None => return Some(0),
                }
            }
        };

        let life_loss = kinds.contains(&"lifeLost") && !kinds.contains(&"damageDealt");
        let mut total = 0_i32;
        let mut per_player = BTreeMap::<&str, i32>::new();
        for event in &self.state.events {
            let life_lost = life_loss.then(|| life_lost_to_damage(event)).flatten();
            if turn.is_some_and(|turn| event.turn_number != turn)
                || since.is_some_and(|since| event.sequence <= since)
                || !(kinds.contains(&event.kind.as_str()) || life_lost.is_some())
                || players.as_ref().is_some_and(|players| {
                    !players.contains(if owned {
                        event.detail["owner"].as_str()
                    } else {
                        event.player_id.as_deref()
                    })
                })
                || object
                    .as_deref()
                    .is_some_and(|object| event.card_instance_id.as_deref() != Some(object))
                || excluded.is_some_and(|excluded| {
                    event.card_instance_id.as_deref() == Some(excluded)
                        && source_since.is_none_or(|since| event.sequence >= since)
                })
                || from_zone.is_some_and(|zone| event.detail["fromZone"].as_str() != Some(zone))
                || damage_source
                    .is_some_and(|source| event.detail["source"].as_str() != Some(source))
                || detail.is_some_and(|fields| {
                    fields.iter().any(|(field, expected)| {
                        recorded_detail(&event.detail, field) != Some(expected)
                    })
                })
                || related
                    .iter()
                    .any(|(field, players)| !players.contains(event.detail[*field].as_str()))
            {
                continue;
            }
            let value = if measure == HistoryMeasure::Cards && !filter.is_null() {
                self.arrival_cards_matching(event, filter)?
            } else {
                if !self.event_object_matches_with(event, filter, resolving)? {
                    continue;
                }
                match life_lost {
                    Some(lost) if measure == HistoryMeasure::Amount => lost,
                    _ => Self::event_measure(event, measure)?,
                }
            };
            total = total.saturating_add(value);
            let tally = per_player
                .entry(event.player_id.as_deref().unwrap_or(""))
                .or_default();
            *tally = tally.saturating_add(value);
        }
        Some(match aggregate {
            HistoryAggregate::Total => total,
            HistoryAggregate::GreatestPerPlayer => per_player.values().copied().max().unwrap_or(0),
        })
    }

    /// Evaluation outside a resolving stack object (static abilities,
    /// intervening-if checks): players relative to the ability controller
    /// and its source.
    pub(super) fn event_history_count(
        &self,
        expression: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
    ) -> Option<i32> {
        self.count_event_history(
            expression,
            source.map(|source| source.instance_id.as_str()),
            source.and_then(|source| self.current_object_first_record(source)),
            None,
            &|reference| {
                numeric_evaluation::source_relative_numeric_player(reference, controller_id, source)
                    .map(str::to_string)
            },
            &|_| None,
        )
    }

    /// Evaluation while a spell is being cast (CR 601.2f): `castingPlayer`
    /// is the player casting it; every other player reference is relative
    /// to the static source and its controller.
    pub(super) fn casting_event_history_count(
        &self,
        expression: &Value,
        caster_id: &str,
        controller_id: &str,
        source: &CardInstance,
    ) -> Option<i32> {
        self.count_event_history(
            expression,
            Some(source.instance_id.as_str()),
            self.current_object_first_record(source),
            None,
            &|reference| {
                if value_kind(reference) == Some("castingPlayer") {
                    return Some(caster_id.to_string());
                }
                numeric_evaluation::source_relative_numeric_player(
                    reference,
                    controller_id,
                    Some(source),
                )
                .map(str::to_string)
            },
            &|_| None,
        )
    }

    /// Evaluation during resolution: players resolved with the stack
    /// object's bindings.
    pub(super) fn runtime_event_history_count(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<i32> {
        let source_since = if stack_object_is_spell(stack_object) {
            // A resolving spell is the object its own cast record created.
            self.stack_object_cast_record(&stack_object.id)
                .map(|record| record.sequence)
        } else {
            self.current_object_first_record(&stack_object.card)
        };
        self.count_event_history(
            expression,
            Some(stack_object.card.instance_id.as_str()),
            source_since,
            Some(&stack_object.card),
            &|reference| self.resolve_player(reference, stack_object, bindings),
            &|reference| match self.resolve_target(reference, stack_object, bindings)? {
                TargetRef::Permanent { instance_id } => Some(instance_id),
                TargetRef::Player { .. }
                | TargetRef::Card { .. }
                | TargetRef::StackObject { .. } => None,
            },
        )
    }
}

/// An event history read while a spell is being cast: its `player` may be
/// the casting player (`castingPlayer`, CR 601.2f), otherwise the ordinary
/// history pattern.
pub(super) fn casting_event_history_supported(expression: &Value) -> bool {
    let mut relative = expression.clone();
    if value_kind(&expression["player"]) == Some("castingPlayer") {
        relative["player"] = json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    }
    event_history_supported(&relative)
}

/// `spellCastOrdinal { spell: triggeringSpell | self, ordinal, where?,
/// period? }`; `period: game` counts every cast record of the game.
pub(super) fn spell_cast_ordinal_supported(condition: &Value) -> bool {
    matches!(
        value_kind(&condition["spell"]),
        Some("triggeringSpell" | "self")
    ) && integer_value(&condition["ordinal"]).is_some_and(|ordinal| ordinal >= 1)
        && condition.get("where").is_none_or(event_filter_supported)
        && condition
            .get("period")
            .is_none_or(|period| period.as_str() == Some("game"))
}

/// The spell whose cast ordinal an atom reads.
pub(super) enum OrdinalSpell<'a> {
    /// The spell a cast trigger observed (its stack id in the decisions).
    Observed,
    /// The cast record of the ability's own source, when it has one.
    Recorded(Option<&'a GameEvent>),
    /// The source spell being cast by `caster`: its record does not exist
    /// yet, so its position is the next one (CR 601.2i). Its predicate is
    /// not read on a record; a filtered ordinal is refused here.
    Prospective { caster: &'a str },
}

impl GameEngine {
    /// The latest cast record of the card `card` is now, when that object
    /// was cast: the spell on the stack, or the permanent it became, which
    /// keeps its cast flag (CR 400.7: a card that was not cast has no
    /// record, even if an earlier incarnation was cast).
    pub(super) fn own_cast_record(&self, card: &CardInstance) -> Option<&GameEvent> {
        if let Some(object) = self.state.stack.iter().rev().find(|object| {
            stack_object_is_spell(object) && object.card.instance_id == card.instance_id
        }) {
            return self.stack_object_cast_record(&object.id);
        }
        if !card.flags.get("wasCast").copied().unwrap_or(false) {
            return None;
        }
        self.events_latest_first().find(|event| {
            event.kind == "spellCast"
                && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
        })
    }

    /// The sequence of the first record of the object `card` is now (CR
    /// 400.7): its own cast record when it is, or became, a cast spell;
    /// otherwise its latest battlefield entry. Records of the same card
    /// before it are records of earlier objects. `None` when no record
    /// starts the object: every record of the card is then its own.
    pub(super) fn current_object_first_record(&self, card: &CardInstance) -> Option<usize> {
        self.own_cast_record(card)
            .or_else(|| {
                self.events_latest_first().find(|event| {
                    event.kind == "permanentEnteredBattlefield"
                        && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
                })
            })
            .map(|record| record.sequence)
    }

    /// The cast record of the stack object `stack_id`.
    pub(super) fn stack_object_cast_record(&self, stack_id: &str) -> Option<&GameEvent> {
        self.events_latest_first().find(|event| {
            event.kind == "spellCast" && event.detail["stackId"].as_str() == Some(stack_id)
        })
    }

    fn events_latest_first(&self) -> impl Iterator<Item = &GameEvent> {
        self.state.events.iter().rev().map(|event| &**event)
    }

    /// Whether the spell is its caster's ORDINAL spell of `where` this turn
    /// (or this game): the matching cast records of that player and period
    /// up to its own (CR 601.2i). The position is fixed when the spell
    /// becomes cast, so a later spell does not change it. Without the
    /// spell's record the atom is false; a spell being cast takes the next
    /// position.
    pub(super) fn spell_cast_ordinal_holds(
        &self,
        condition: &Value,
        decisions: &BTreeMap<String, Value>,
        spell: OrdinalSpell<'_>,
    ) -> bool {
        let Some(ordinal) = integer_value(&condition["ordinal"]).map(i64::from) else {
            return false;
        };
        let whole_game = condition["period"].as_str() == Some("game");
        let filter = condition.get("where").unwrap_or(&Value::Null);
        let record = match spell {
            OrdinalSpell::Observed => {
                let Some(stack_id) = decisions.get("triggeringStackId").and_then(Value::as_str)
                else {
                    return false;
                };
                self.stack_object_cast_record(stack_id)
            }
            OrdinalSpell::Recorded(record) => record,
            OrdinalSpell::Prospective { caster } => {
                if !filter.is_null() {
                    return false;
                }
                let earlier = self
                    .state
                    .events
                    .iter()
                    .filter(|event| {
                        event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(caster)
                            && (whole_game || event.turn_number == self.state.turn_number)
                    })
                    .count();
                return i64::try_from(earlier)
                    .is_ok_and(|earlier| earlier.saturating_add(1) == ordinal);
            }
        };
        let Some(record) = record else {
            return false;
        };
        if self.event_object_matches(record, filter) != Some(true) {
            return false;
        }
        let mut position = 0_i64;
        for event in &self.state.events {
            if event.sequence > record.sequence
                || event.kind != "spellCast"
                || (!whole_game && event.turn_number != record.turn_number)
                || event.player_id != record.player_id
            {
                continue;
            }
            match self.event_object_matches(event, filter) {
                Some(true) => position = position.saturating_add(1),
                Some(false) => {}
                None => return false,
            }
        }
        position == ordinal
    }
}

/// `departedObjectMatches { object, where }`: a target's type-line predicate
/// read on its last known information (CR 608.2h). Only type-line atoms are
/// recorded by a departure.
pub(super) fn departed_object_condition_supported(condition: &Value) -> bool {
    fn type_line_atoms(filter: &Value, depth: usize) -> bool {
        depth < 32
            && match value_kind(filter) {
                Some(
                    "cardTypeContains" | "subtypeContains" | "typeLineContains" | "isLegendary"
                    | "isBasic",
                ) => filter["value"].is_string() || filter.get("value").is_none(),
                Some(kind) if state_condition_atoms::departure_record_atom(kind) => {
                    state_condition_atoms::departure_record_atom_supported(filter)
                }
                Some("not") => type_line_atoms(&filter["operand"], depth + 1),
                Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
                    !operands.is_empty()
                        && operands
                            .iter()
                            .all(|operand| type_line_atoms(operand, depth + 1))
                }),
                _ => false,
            }
    }
    target_reference_supported(&condition["object"]) && type_line_atoms(&condition["where"], 0)
}

impl GameEngine {
    /// The target while it is still on the battlefield, else the type line
    /// its latest departure from the battlefield recorded. A target without
    /// either has no characteristic: the condition is false.
    pub(super) fn departed_object_matches(
        &self,
        condition: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> bool {
        let Some(TargetRef::Permanent { instance_id }) =
            self.resolve_target(&condition["object"], stack_object, bindings)
        else {
            return false;
        };
        if self.permanent_position(&instance_id).is_some() {
            let current = json!({
                "kind": "objectMatchesFilter",
                "object": condition["object"].clone(),
                "where": condition["where"].clone(),
            });
            return self.object_condition_matches(
                &current,
                stack_object,
                bindings,
                &stack_object.decisions,
            );
        }
        let Some(departure) = self.state.events.iter().rev().find(|event| {
            event.kind == "permanentLeftBattlefield"
                && event.card_instance_id.as_deref() == Some(instance_id.as_str())
        }) else {
            return false;
        };
        state_condition_atoms::departure_record_matches(&departure.detail, &condition["where"], 0)
            .unwrap_or(false)
    }
}

/// The players a damage history relation names (`to you`, `to an opponent`,
/// `to a player`) relative to the ability controller. An unknown relation
/// names no player, so the predicate is false and refused by its support
/// check rather than matching every damage event.
fn damaged_player_relation_holds(
    relation: &str,
    damaged: &str,
    ability_controller: &str,
) -> Option<bool> {
    match relation {
        "abilityController" => Some(damaged == ability_controller),
        // Two-player and free-for-all games: every other player is an
        // opponent (CR 102.2, 102.3).
        "opponentOfAbilityController" => Some(damaged != ability_controller),
        "anyPlayer" => Some(true),
        _ => None,
    }
}

/// Whether `{ kind: dealtDamageToPlayerThisTurn, recipient, combatOnly }`
/// is well formed.
pub(super) fn dealt_damage_to_player_supported(filter: &Value) -> bool {
    filter["recipient"]
        .as_str()
        .is_some_and(|relation| damaged_player_relation_holds(relation, "", "").is_some())
        && filter.get("combatOnly").is_none_or(Value::is_boolean)
}

impl GameEngine {
    /// `that dealt [combat] damage to PLAYER this turn` (CR 120.1, 510.2):
    /// a damage event of this turn whose source is this permanent, whose
    /// recipient is a player of the relation (relative to the ability
    /// controller) and, when `combatOnly`, that was combat damage. Only
    /// positive amounts are damage dealt (CR 120.8).
    pub(super) fn permanent_dealt_damage_to_player_this_turn(
        &self,
        permanent: &CardInstance,
        filter: &Value,
        ability_controller: &str,
    ) -> bool {
        let Some(relation) = filter["recipient"].as_str() else {
            return false;
        };
        let combat_only = filter["combatOnly"].as_bool().unwrap_or(false);
        self.state.events.iter().any(|event| {
            event.turn_number == self.state.turn_number
                && event.kind == "damageDealt"
                && event.card_instance_id.is_none()
                && event.detail["source"].as_str() == Some(permanent.instance_id.as_str())
                && event.detail["amount"]
                    .as_i64()
                    .is_some_and(|amount| amount > 0)
                && (!combat_only || event.detail["combat"].as_bool() == Some(true))
                && event.player_id.as_deref().is_some_and(|damaged| {
                    damaged_player_relation_holds(relation, damaged, ability_controller)
                        .unwrap_or(false)
                })
        })
    }
}

impl GameEngine {
    /// The draw matcher of `cardDrawn` observers (CR 121.1): the first
    /// `cardDrawn` alternative of `rule`, read on the latest draw of
    /// `drawing_player_id`, which is already recorded. Its player relation
    /// is relative to the observer's controller (a card outside the
    /// battlefield carries its owner); `drawOrdinal` is the draw's position
    /// among that player's draws this turn; `exceptFirstInDrawStep` skips
    /// the first draw of the draw step; `duringOpponentTurn` reads the
    /// active player. Every observer zone shares this one matcher.
    pub(super) fn card_drawn_rule_observed(
        &self,
        rule: &Value,
        source: &CardInstance,
        drawing_player_id: &str,
    ) -> bool {
        let Some(event) = triggered_event_variants(&rule["event"])
            .into_iter()
            .find(|event| value_kind(event) == Some("cardDrawn"))
        else {
            return false;
        };
        let active_player_id = self.state.players[self.state.active_player].id.as_str();
        let during_opponent_turn = event["duringOpponentTurn"].as_bool() == Some(true);
        let expected_ordinal = integer_value(&event["drawOrdinal"]);
        let draw_ordinal = self
            .state
            .events
            .iter()
            .filter(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "cardDrawn"
                    && event.player_id.as_deref() == Some(drawing_player_id)
            })
            .count() as i32;
        let matches_player = if event["anyPlayer"].as_bool() == Some(true) {
            true
        } else if event["opponentOfSourceController"].as_bool() == Some(true) {
            source.controller != drawing_player_id
        } else {
            source.controller == drawing_player_id
        };
        let except_first_draw_step = event["exceptFirstInDrawStep"].as_bool() == Some(true)
            && self.state.step == GameStep::Draw
            && self
                .state
                .events
                .iter()
                .filter(|recorded| {
                    recorded.turn_number == self.state.turn_number
                        && recorded.step == GameStep::Draw
                        && recorded.kind == "cardDrawn"
                        && recorded.player_id.as_deref() == Some(drawing_player_id)
                })
                .count()
                == 1;
        matches_player
            && expected_ordinal.is_none_or(|ordinal| ordinal == draw_ordinal)
            && !except_first_draw_step
            && (!during_opponent_turn || active_player_id != source.controller)
    }
}

#[cfg(test)]
#[path = "event_history_recipient_tests.rs"]
mod recipient_tests;
