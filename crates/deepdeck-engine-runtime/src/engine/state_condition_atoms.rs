//! Player-designation, turn and zone atoms of the condition language.
//!
//! - `playerIsMonarch { player }` (CR 724.1): the player is the monarch.
//! - `playerWasStartingPlayer { player }` (CR 103.1): the player took the
//!   game's first turn.
//! - `isPlayersTurn { player }` (CR 500.1): the player is the active player.
//! - `playerHasInitiative { player }` (CR 725.1): the player has the
//!   initiative.
//! - `playerIsOpponentOf { player, of }` (CR 102.2): the two players are
//!   different players of the game (a game without teams), e.g. the player
//!   activating an ability only the source controller's opponents may
//!   activate (CR 602.2).
//! - `ringBearerChosen { player, excludeObject? }` (CR 701.54a): the
//!   player's latest temptation by the Ring chose a Ring-bearer, other than
//!   the source when `excludeObject` names it. The choice is read on the
//!   temptation record, so a bearer that later left keeps the choice made.
//! - `objectInZone { object, zones }` (CR 400.1): the referenced object is in
//!   one of the zones.
//! - `topCardMatches { player, zone, where }` (CR 401.1, 404.1): the top card
//!   of the player's library or graveyard satisfies the printed card filter;
//!   an empty zone has no top card.
//! - `colorIsMostCommon { color, where, tieAllowed }` (CR 105.1): among the
//!   permanents of `where`, the color's count is greater than (or, with
//!   `tieAllowed`, at least) every other color's.
//! - `castChoiceMade { spell: self, choice, mode?, manaCost? }` (CR
//!   601.2b-f): a choice made for the source as it was cast (`gift`,
//!   `teamwork`, an `alternativeCost` by casting mode or printed mana cost),
//!   read on the resolving spell's decisions or on the record the permanent
//!   it became keeps (`cast_events::cast_choice_flags`).
//! - `spellCastOrdinal` (`event_history.rs`): the observed spell's position
//!   among its caster's spells this turn.
//! - `isFirstTurnOfGame` (CR 103.8, 500.1): the current turn is the game's
//!   first turn.
//!
//! Player quantities of the shared numeric language (`numeric_quantities`):
//!
//! - `partySize { player }` (CR 700.8): up to one each of Cleric, Rogue,
//!   Warrior and Wizard among the creatures the player controls, as one
//!   maximum assignment.
//! - `startingLifeTotal { player }` (CR 103.4).
//!
//! Devotion to one or more colors is the shared `devotion { player, colors }`
//! quantity (CR 700.5a), not a condition-only measure.
//!
//! The continuous evaluator knows its reference player and the source only:
//! a player atom there names the reference player (`controllerOf self`,
//! which a `playerQuantifier` member is bound to), and a zone atom names the
//! source. At resolution every player and object reference the shared
//! resolvers know is read; an unresolved one makes the atom false, as for
//! every other atom of the infallible evaluator.
use super::*;

const PLAYER_ATOMS: &[&str] = &[
    "playerIsMonarch",
    "playerWasStartingPlayer",
    "isPlayersTurn",
    "playerHasInitiative",
];
/// The player record of a player's speed (CR 702.179), the same record the
/// speed increase and `playerSpeed` read.
pub(super) const SPEED_COUNTER: &str = "speed";
/// CR 702.179f: a player has max speed at speed 4.
pub(super) const MAX_SPEED: i32 = 4;
const RING_BEARER_CHOSEN: &str = "ringBearerChosen";
const PLAYER_IS_OPPONENT_OF: &str = "playerIsOpponentOf";
const OBJECT_IN_ZONE: &str = "objectInZone";
/// The cast record one permanent keeps (CR 601.2a): whether it was cast, and
/// with `fromHand` whether from a hand.
const OBJECT_WAS_CAST: &str = "objectWasCast";
const TOP_CARD: &str = "topCardMatches";
const MOST_COMMON_COLOR: &str = "colorIsMostCommon";
const CAST_CHOICE: &str = "castChoiceMade";
const SPELL_CAST_ORDINAL: &str = "spellCastOrdinal";
const FIRST_TURN_OF_GAME: &str = "isFirstTurnOfGame";

/// A cast choice as the casting declaration records it, before the spell
/// keeps it as a flag (CR 601.2b-c: a target a branch of the chosen gift or
/// cost acts on is declared only when that choice was made). Only choices a
/// declaration decision names; any other choice is not made yet.
fn declared_cast_choice(condition: &Value, decisions: &BTreeMap<String, Value>) -> bool {
    match condition["choice"].as_str() {
        Some("gift") => decisions.get("giftRecipient").is_some_and(Value::is_string),
        Some("teamwork") => decisions.get("teamworkPaid").and_then(Value::as_bool) == Some(true),
        Some("escape") => decisions.get("useEscape").and_then(Value::as_bool) == Some(true),
        Some("foretell") => decisions.get("useForetell").and_then(Value::as_bool) == Some(true),
        // CR 702.166b, 601.2b: the bargain cost is the optional additional
        // cost announced as `pay` before the total cost is determined
        // (601.2f), so `This spell costs {1} less to cast if it's bargained`
        // reads the announcement. The parser lowers this choice only for a
        // face whose own bargain keyword produces it.
        Some("bargain") => additional_cost_announced(decisions),
        _ => false,
    }
}

/// Whether the casting declaration announced the optional additional cost
/// (`additionalCostMode` = `pay`, one mode or one of several).
pub(super) fn additional_cost_announced(decisions: &BTreeMap<String, Value>) -> bool {
    decisions.get("additionalCostMode").is_some_and(|mode| {
        mode.as_str() == Some("pay")
            || mode
                .as_array()
                .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some("pay")))
    })
}

/// The cast decision that keeps the cast-time facts of a spell (CR 601.2i):
/// `{ KEY: held }` for every `revealedCard` / `stateAsCast` cast choice its
/// rules read, keyed by `as_cast_key`.
pub(super) const CAST_TIME_SNAPSHOT: &str = "castTimeSnapshot";

/// The cast choices fixed as the spell became cast rather than declared:
/// `you revealed a Dragon card` (the optional reveal additional cost paid
/// with a card of the query) and `you controlled a Dragon as you cast this
/// spell` (a controller state evaluated at that moment).
pub(super) fn is_as_cast_choice(condition: &Value) -> bool {
    value_kind(condition) == Some(CAST_CHOICE)
        && matches!(
            condition["choice"].as_str(),
            Some("revealedCard" | "stateAsCast")
        )
}

/// The snapshot key of one cast-time choice: its complete condition, so two
/// readers of the same fact share one record.
pub(super) fn as_cast_key(condition: &Value) -> String {
    condition.to_string()
}

/// The flag the permanent a spell became keeps for a cast-time choice
/// its snapshot recorded as held.
pub(super) fn as_cast_flag(key: &str) -> String {
    format!("castTime:{key}")
}

/// The flags of every cast-time choice a spell's snapshot recorded as held.
pub(super) fn as_cast_flags(decisions: &BTreeMap<String, Value>) -> Vec<String> {
    decisions
        .get(CAST_TIME_SNAPSHOT)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, held)| held.as_bool() == Some(true))
        .map(|(key, _)| as_cast_flag(key))
        .collect()
}

/// Whether a cast-time choice is evaluable: a card predicate for the
/// revealed card, a supported condition for the cast-time state.
pub(super) fn as_cast_choice_supported(condition: &Value) -> bool {
    match condition["choice"].as_str() {
        Some("revealedCard") => {
            !condition["where"].is_null() && card_filter_supported(&condition["where"])
        }
        Some("stateAsCast") => {
            !condition["condition"].is_null() && condition_supported(&condition["condition"])
        }
        _ => false,
    }
}

/// The cast-time choices a spell's rules read, in rule order, deduplicated.
fn as_cast_choices(rules: &[Value]) -> Vec<Value> {
    fn collect(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                if is_as_cast_choice(value) {
                    if !found.contains(value) {
                        found.push(value.clone());
                    }
                    return;
                }
                map.values().for_each(|child| collect(child, found));
            }
            Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    rules.iter().for_each(|rule| collect(rule, &mut found));
    found
}

impl GameEngine {
    /// Fixes the cast-time facts of the spell `stack_id` as it becomes cast
    /// (CR 601.2i), after its costs are paid: each `revealedCard` /
    /// `stateAsCast` choice its rules read is evaluated now and kept in its
    /// decisions, so resolution and the permanent it becomes read the
    /// moment of casting, not the current state. `targets` are the cast's
    /// chosen objects, among them the card a reveal cost revealed.
    pub(super) fn record_cast_time_snapshot(
        &mut self,
        stack_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return;
        };
        let stack_object = &self.state.stack[index];
        let choices = as_cast_choices(stack_object.card.definition.printed_rules());
        if choices.is_empty() {
            return;
        }
        let controller = stack_object.controller.clone();
        let decisions = stack_object.decisions.clone();
        let card = stack_object.card.clone();
        let hand = self
            .player_index(&controller)
            .map(|player_index| self.state.players[player_index].hand.clone())
            .unwrap_or_default();
        let snapshot = choices
            .iter()
            .map(|choice| {
                let held = match choice["choice"].as_str() {
                    // CR 601.2b, 601.2h: the reveal is the announced optional
                    // additional cost; the revealed card is still in hand.
                    Some("revealedCard") => additional_cost_announced(&decisions)
                        && targets.iter().any(|(id, target)| {
                            id.starts_with("additionalCostReveal")
                                && matches!(target, TargetRef::Card { instance_id }
                                if hand.iter().any(|card| {
                                    card.instance_id == *instance_id
                                        && matches_card_filter(&card.definition, &choice["where"])
                                }))
                        }),
                    Some("stateAsCast") => self.condition_value_with_source(
                        &choice["condition"],
                        &controller,
                        &decisions,
                        Some(&card),
                    ),
                    _ => false,
                };
                (as_cast_key(choice), Value::Bool(held))
            })
            .collect::<serde_json::Map<_, _>>();
        self.state.stack[index]
            .decisions
            .insert(CAST_TIME_SNAPSHOT.to_string(), Value::Object(snapshot));
    }
}

/// The colors a color rank compares (CR 105.1).
const COLORS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];

/// The creature types that fill a party (CR 700.8).
const PARTY_ROLES: [&str; 4] = ["Cleric", "Rogue", "Warrior", "Wizard"];

/// The engine zone names an `objectInZone` atom may list.
const ZONES: &[&str] = &[
    "battlefield",
    "graveyard",
    "exile",
    "hand",
    "library",
    "stack",
    "commandZone",
];

/// Whether this module evaluates conditions of `kind`.
pub(super) fn owns(kind: &str) -> bool {
    matches!(
        kind,
        OBJECT_IN_ZONE
            | OBJECT_WAS_CAST
            | TOP_CARD
            | MOST_COMMON_COLOR
            | CAST_CHOICE
            | SPELL_CAST_ORDINAL
            | RING_BEARER_CHOSEN
            | FIRST_TURN_OF_GAME
            | PLAYER_IS_OPPONENT_OF
    ) || PLAYER_ATOMS.contains(&kind)
}

pub(super) fn supported(condition: &Value) -> bool {
    match value_kind(condition) {
        Some(kind) if PLAYER_ATOMS.contains(&kind) => {
            singular_player_reference_supported(&condition["player"])
        }
        Some(OBJECT_IN_ZONE) => {
            object_condition::object_condition_reference_supported(&condition["object"])
                && condition["zones"].as_array().is_some_and(|zones| {
                    !zones.is_empty()
                        && zones
                            .iter()
                            .all(|zone| zone.as_str().is_some_and(|zone| ZONES.contains(&zone)))
                })
        }
        Some(OBJECT_WAS_CAST) => {
            object_condition::object_condition_reference_supported(&condition["object"])
                && condition.get("fromHand").is_none_or(Value::is_boolean)
                && condition
                    .get("caster")
                    .is_none_or(singular_player_reference_supported)
        }
        Some(TOP_CARD) => {
            singular_player_reference_supported(&condition["player"])
                && matches!(condition["zone"].as_str(), Some("library" | "graveyard"))
                && !condition["where"].is_null()
                && card_filter_supported(&condition["where"])
        }
        Some(MOST_COMMON_COLOR) => {
            condition["color"]
                .as_str()
                .is_some_and(|color| COLORS.contains(&color))
                && (condition["where"].is_null() || permanent_filter_supported(&condition["where"]))
                && condition["tieAllowed"].is_boolean()
        }
        Some(CAST_CHOICE) => cast_events::cast_choice_supported(condition),
        Some(SPELL_CAST_ORDINAL) => event_history::spell_cast_ordinal_supported(condition),
        Some(FIRST_TURN_OF_GAME) => true,
        Some(PLAYER_IS_OPPONENT_OF) => {
            singular_player_reference_supported(&condition["player"])
                && singular_player_reference_supported(&condition["of"])
        }
        Some(RING_BEARER_CHOSEN) => {
            singular_player_reference_supported(&condition["player"])
                && condition.get("excludeObject").is_none_or(|object| {
                    matches!(value_kind(object), Some("self" | "abilitySource"))
                })
        }
        _ => false,
    }
}

/// The player a player atom names in the continuous evaluation, which knows
/// the reference player (`abilityController`, `controllerOf self`: the
/// controller of the static ability, or the player who would activate the
/// ability) and the source. `controllerOfObject self` is the object's own
/// controller, which differs from the reference player when another player
/// activates one of its abilities (CR 602.2). Any other reference is
/// unresolved here, which makes the atom false.
fn continuous_player<'a>(
    player: &Value,
    controller_id: &'a str,
    source: Option<&'a CardInstance>,
) -> Option<&'a str> {
    let source_object = matches!(
        value_kind(&player["object"]),
        Some("self" | "abilitySource")
    );
    match value_kind(player) {
        Some("abilityController") => Some(controller_id),
        Some("controllerOf") if source_object => Some(controller_id),
        Some("controllerOfObject") if source_object => {
            source.map(|source| source.controller.as_str())
        }
        _ => None,
    }
}

/// `Some(valid)` for a player quantity this module owns (`partySize`,
/// `startingLifeTotal`), `None` otherwise.
pub(super) fn player_quantity_supported(expression: &Value) -> Option<bool> {
    let supported = match value_kind(expression) {
        Some("partySize" | "startingLifeTotal") => {
            player_reference_supported(&expression["player"])
        }
        _ => return None,
    };
    Some(supported)
}

/// The size of the largest party among `roles_of` each creature (CR
/// 700.8): a maximum assignment of creatures to distinct roles.
fn party_size(roles_of: &[[bool; 4]]) -> i32 {
    fn assign(
        creature: usize,
        roles_of: &[[bool; 4]],
        holder: &mut [Option<usize>; 4],
        visited: &mut [bool; 4],
    ) -> bool {
        for role in 0..4 {
            if !roles_of[creature][role] || visited[role] {
                continue;
            }
            visited[role] = true;
            if holder[role].is_none_or(|other| assign(other, roles_of, holder, visited)) {
                holder[role] = Some(creature);
                return true;
            }
        }
        false
    }
    let mut holder = [None; 4];
    let mut size = 0;
    for creature in 0..roles_of.len() {
        let mut visited = [false; 4];
        if assign(creature, roles_of, &mut holder, &mut visited) {
            size += 1;
        }
        if size == 4 {
            break;
        }
    }
    size
}

/// Whether `zones` (an `objectInZone` list) names `zone`.
fn zones_contain(zones: &Value, zone: &str) -> bool {
    zones.as_array().is_some_and(|zones| {
        zones
            .iter()
            .any(|candidate| candidate.as_str() == Some(zone))
    })
}

impl GameEngine {
    /// The permanent state a departure record keeps beside its type line (CR
    /// 608.2h): its counters, tapped and combat status, token status, its
    /// effective colors and its damage history of this turn as it last
    /// existed on the battlefield. A departed permanent is dealt no further
    /// damage, so the turn's history is complete when it leaves.
    pub(super) fn departure_state_record(&self, permanent: &CardInstance) -> Value {
        let flag = |name: &str| permanent.flags.get(name).copied().unwrap_or(false);
        let id = permanent.instance_id.as_str();
        // A damage record names its damaged permanent as the event's card
        // (`damage_execution.rs`) and the damage source in `detail.source`.
        let damage_this_turn = |dealt_to_it: bool| {
            self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
                    && if dealt_to_it {
                        event.card_instance_id.as_deref() == Some(id)
                            || event.detail["targetPermanentId"].as_str() == Some(id)
                    } else {
                        event.detail["source"].as_str() == Some(id)
                    }
            })
        };
        json!({
            "counters": permanent.counters,
            "tapped": permanent.tapped,
            "attacking": flag("attacking"),
            "blocking": flag("blocking"),
            "token": permanent.definition.is_token,
            "colors": self.permanent_color_symbols(permanent).into_iter().collect::<Vec<_>>(),
            "wasDealtDamageThisTurn": damage_this_turn(true),
            "dealtDamageThisTurn": damage_this_turn(false),
        })
    }
}

/// The permanent-state atoms a departure record answers.
pub(super) fn departure_record_atom(kind: &str) -> bool {
    matches!(
        kind,
        "hasCounter"
            | "isTapped"
            | "isAttacking"
            | "isBlocking"
            | "isToken"
            | "colorContains"
            | "colorDoesNotContain"
            | "wasDealtDamageThisTurn"
            | "dealtDamageThisTurn"
            | "departedToGraveyard"
    )
}

pub(super) fn departure_record_atom_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("hasCounter") => {
            filter.get("counter").is_none_or(Value::is_string)
                && filter
                    .get("minimum")
                    .is_none_or(|value| integer_value(value).is_some())
                && filter
                    .get("maximum")
                    .is_none_or(|value| integer_value(value).is_some())
        }
        Some("colorContains" | "colorDoesNotContain") => filter["value"]
            .as_str()
            .is_some_and(|color| color_name_to_symbol(color).is_some()),
        Some(kind) => departure_record_atom(kind),
        None => false,
    }
}

/// A predicate over a permanent that left the battlefield, read from its
/// departure record: the recorded type line for type-line atoms, and the
/// recorded last known state for counters, tapped and combat status and
/// token status. A record without that state answers nothing (`None`), so
/// the condition is false rather than read on the card in its new zone.
pub(super) fn departure_record_matches(
    detail: &Value,
    filter: &Value,
    depth: usize,
) -> Option<bool> {
    if depth >= 32 {
        return None;
    }
    let state = &detail["lastKnownState"];
    match value_kind(filter) {
        Some("not") => {
            departure_record_matches(detail, &filter["operand"], depth + 1).map(|value| !value)
        }
        Some("and") => {
            let mut all = true;
            for operand in filter["operands"].as_array()? {
                all &= departure_record_matches(detail, operand, depth + 1)?;
            }
            Some(all)
        }
        Some("or") => {
            let mut any = false;
            for operand in filter["operands"].as_array()? {
                any |= departure_record_matches(detail, operand, depth + 1)?;
            }
            Some(any)
        }
        Some("hasCounter") => {
            let counters: BTreeMap<String, i32> =
                serde_json::from_value(state.get("counters")?.clone()).ok()?;
            Some(counter_presence_matches(&counters, filter))
        }
        Some("isTapped") => state.get("tapped")?.as_bool(),
        Some("isAttacking") => state.get("attacking")?.as_bool(),
        Some("isBlocking") => state.get("blocking")?.as_bool(),
        // The effective colors it had (CR 105.2, 608.2h); a record written
        // before colors were captured answers nothing.
        Some(kind @ ("colorContains" | "colorDoesNotContain")) => {
            let symbol = color_name_to_symbol(filter["value"].as_str()?)?;
            let had = state
                .get("colors")?
                .as_array()?
                .iter()
                .any(|color| color.as_str() == Some(symbol));
            Some(if kind == "colorContains" { had } else { !had })
        }
        Some(kind @ ("wasDealtDamageThisTurn" | "dealtDamageThisTurn")) => {
            state.get(kind)?.as_bool()
        }
        // `dies this way` of one departed target (CR 700.4): the departure
        // put it into a graveyard.
        Some("departedToGraveyard") => Some(detail["destination"].as_str()? == "graveyard"),
        _ => event_history::type_line_filter(
            detail["typeLine"].as_str()?,
            detail["wasCreature"].as_bool(),
            state.get("token").and_then(Value::as_bool),
            filter,
        ),
    }
}

impl GameEngine {
    /// The zone an object is in now, by its instance: the battlefield, the
    /// stack, or the card zone that holds it.
    fn current_zone_of_instance(&self, instance_id: &str) -> Option<&'static str> {
        if self.permanent_position(instance_id).is_some() {
            return Some("battlefield");
        }
        // A card is on the stack as a spell; an ability on the stack whose
        // source is the card leaves the card where it is (CR 113.7a, 405.1).
        if self.state.stack.iter().any(|object| {
            object.card.instance_id == instance_id
                && !matches!(
                    object.ability_kind.as_deref(),
                    Some("triggeredAbility" | "activatedAbility" | "manaAbility")
                )
        }) {
            return Some("stack");
        }
        self.card_outside_battlefield_zone(instance_id)
    }

    /// `objectWasCast` for one object: the cast record the permanent keeps
    /// from the spell it was (CR 601.2a), `fromHand` for its hand origin and
    /// `caster` for the player who cast it (`you cast it`), whoever controls
    /// the permanent now. `caster_id` is that player, resolved by the caller;
    /// a `caster` that names no player matches nothing. A card that left the
    /// battlefield is a new object that keeps no such record (CR 400.7), so
    /// the condition is false for it.
    fn object_was_cast(
        &self,
        instance_id: &str,
        condition: &Value,
        caster_id: Option<&str>,
    ) -> bool {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return false;
        };
        let flag = if condition["fromHand"].as_bool() == Some(true) {
            "wasCastFromHand"
        } else {
            "wasCast"
        };
        let flags = &self.state.players[player_index].battlefield[card_index].flags;
        let recorded = flags.get(flag).copied().unwrap_or(false);
        if condition.get("caster").is_none() {
            return recorded;
        }
        recorded
            && caster_id.is_some_and(|caster| {
                flags
                    .get(&cast_events::caster_flag(caster))
                    .copied()
                    .unwrap_or(false)
            })
    }

    fn instance_in_zones(&self, instance_id: &str, zones: &Value) -> bool {
        self.current_zone_of_instance(instance_id)
            .is_some_and(|zone| zones_contain(zones, zone))
    }

    /// `topCardMatches` for one player: the last card of the ordered zone is
    /// its top (CR 401.1, 404.1).
    fn top_card_matches(&self, condition: &Value, player_id: &str) -> bool {
        let Ok(player_index) = self.player_index(player_id) else {
            return false;
        };
        let player = &self.state.players[player_index];
        let top = match condition["zone"].as_str() {
            Some("library") => player.library.last(),
            Some("graveyard") => player.graveyard.last(),
            _ => None,
        };
        top.is_some_and(|card| matches_card_filter(&card.definition, &condition["where"]))
    }

    /// `colorIsMostCommon` over every permanent of a player still in the
    /// game that satisfies `where`, read on its effective colors.
    fn color_is_most_common(&self, condition: &Value) -> bool {
        let Some(color) = condition["color"].as_str() else {
            return false;
        };
        let counted = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|card| {
                condition["where"].is_null()
                    || self.permanent_state_matches(card, &condition["where"])
            })
            .collect::<Vec<_>>();
        let count_of = |name: &str| {
            let filter = json!({ "kind": "colorContains", "value": name });
            counted
                .iter()
                .filter(|card| self.permanent_state_matches(card, &filter))
                .count()
        };
        let own = count_of(color);
        let tie_allowed = condition["tieAllowed"].as_bool() == Some(true);
        COLORS.iter().filter(|other| **other != color).all(|other| {
            let theirs = count_of(*other);
            if tie_allowed {
                own >= theirs
            } else {
                own > theirs
            }
        })
    }

    /// The source's own record of a cast choice: its battlefield
    /// incarnation's flags, else the flags the source card carries.
    fn source_cast_choice_recorded(&self, condition: &Value, source: &CardInstance) -> bool {
        let Some(flag) = cast_events::cast_choice_flag(condition) else {
            return false;
        };
        self.permanent_position(&source.instance_id)
            .map(|(player_index, card_index)| {
                &self.state.players[player_index].battlefield[card_index].flags
            })
            .unwrap_or(&source.flags)
            .get(&flag)
            .copied()
            .unwrap_or(false)
    }

    /// `Some(value)` for a player quantity this module owns, for the player
    /// the expression names (already resolved to `player_id`).
    pub(super) fn player_quantity(
        &self,
        expression: &Value,
        player_id: &str,
    ) -> Option<Option<i32>> {
        player_quantity_supported(expression)?;
        let Ok(player_index) = self.player_index(player_id) else {
            return Some(None);
        };
        let player = &self.state.players[player_index];
        let value = match value_kind(expression) {
            Some("startingLifeTotal") => Some(player.starting_life),
            Some("partySize") => {
                let roles_of = player
                    .battlefield
                    .iter()
                    .filter(|card| self.permanent_is_creature(card))
                    .map(|card| {
                        PARTY_ROLES.map(|role| {
                            self.permanent_state_matches(
                                card,
                                &json!({ "kind": "subtypeContains", "value": role }),
                            )
                        })
                    })
                    .filter(|roles| roles.iter().any(|role| *role))
                    .collect::<Vec<_>>();
                Some(party_size(&roles_of))
            }
            _ => return None,
        };
        Some(value)
    }

    /// CR 102.2: in a game without teams every other player still in the
    /// game is an opponent.
    fn players_are_opponents(&self, player_id: &str, of: &str) -> bool {
        player_id != of
            && [player_id, of].iter().all(|id| {
                self.player_index(id)
                    .is_ok_and(|index| !self.state.players[index].has_lost)
            })
    }

    fn player_state_atom_holds(&self, kind: &str, player_id: &str) -> bool {
        match kind {
            "playerIsMonarch" => self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("monarch")
                    && modifier["playerId"].as_str() == Some(player_id)
            }),
            "playerWasStartingPlayer" => self
                .state
                .players
                .get(self.starting_player)
                .is_some_and(|player| player.id == player_id),
            "isPlayersTurn" => self
                .state
                .players
                .get(self.state.active_player)
                .is_some_and(|player| player.id == player_id),
            "playerHasInitiative" => self.initiative_holder().as_deref() == Some(player_id),
            _ => false,
        }
    }

    /// `ringBearerChosen` for one player: the Ring-bearer the player's
    /// latest temptation record chose (CR 701.54a), compared with the
    /// excluded source. No temptation, or one without a creature to choose,
    /// chose no Ring-bearer.
    fn ring_bearer_chosen(
        &self,
        condition: &Value,
        player_id: &str,
        source_id: Option<&str>,
    ) -> bool {
        let Some(bearer) = self
            .state
            .events
            .iter()
            .rev()
            .find(|event| {
                event.kind == "ringTempted" && event.player_id.as_deref() == Some(player_id)
            })
            .and_then(|event| event.card_instance_id.as_deref())
        else {
            return false;
        };
        match condition.get("excludeObject") {
            None => true,
            Some(_) => source_id.is_some_and(|source_id| source_id != bearer),
        }
    }

    /// The continuous evaluation: the reference player and the source.
    pub(super) fn state_condition_atom_with_source(
        &self,
        condition: &Value,
        controller_id: &str,
        source: Option<&CardInstance>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(condition) {
            Some(TOP_CARD) => numeric_evaluation::source_relative_numeric_player(
                &condition["player"],
                controller_id,
                source,
            )
            .is_some_and(|player_id| self.top_card_matches(condition, player_id)),
            Some(MOST_COMMON_COLOR) => self.color_is_most_common(condition),
            Some(FIRST_TURN_OF_GAME) => self.state.turn_number == 1,
            Some(CAST_CHOICE) => match source {
                Some(source) => self.source_cast_choice_recorded(condition, source),
                // A casting declaration reads the choices it already made.
                None => declared_cast_choice(condition, decisions),
            },
            Some(SPELL_CAST_ORDINAL) => {
                let spell = if value_kind(&condition["spell"]) == Some("self") {
                    match source {
                        // A spell on the stack or the permanent it became
                        // reads its own record; elsewhere it is being cast.
                        Some(source)
                            if source.flags.get("wasCast").copied().unwrap_or(false)
                                || self.state.stack.iter().any(|object| {
                                    stack_object_is_spell(object)
                                        && object.card.instance_id == source.instance_id
                                }) =>
                        {
                            event_history::OrdinalSpell::Recorded(self.own_cast_record(source))
                        }
                        _ => event_history::OrdinalSpell::Prospective {
                            caster: controller_id,
                        },
                    }
                } else {
                    event_history::OrdinalSpell::Observed
                };
                self.spell_cast_ordinal_holds(condition, decisions, spell)
            }
            Some(RING_BEARER_CHOSEN) => numeric_evaluation::source_relative_numeric_player(
                &condition["player"],
                controller_id,
                source,
            )
            .is_some_and(|player_id| {
                self.ring_bearer_chosen(
                    condition,
                    player_id,
                    source.map(|source| source.instance_id.as_str()),
                )
            }),
            Some(OBJECT_IN_ZONE) => {
                matches!(
                    value_kind(&condition["object"]),
                    Some("self" | "abilitySource")
                ) && source.is_some_and(|source| {
                    self.instance_in_zones(&source.instance_id, &condition["zones"])
                })
            }
            // Continuously, only the source names an object.
            Some(OBJECT_WAS_CAST) => {
                matches!(
                    value_kind(&condition["object"]),
                    Some("self" | "abilitySource")
                ) && source.is_some_and(|source| {
                    let caster =
                        continuous_player(&condition["caster"], controller_id, Some(source));
                    self.object_was_cast(&source.instance_id, condition, caster)
                })
            }
            Some(PLAYER_IS_OPPONENT_OF) => {
                continuous_player(&condition["player"], controller_id, source)
                    .zip(continuous_player(&condition["of"], controller_id, source))
                    .is_some_and(|(player_id, of)| self.players_are_opponents(player_id, of))
            }
            Some(kind) => continuous_player(&condition["player"], controller_id, source)
                .is_some_and(|player_id| self.player_state_atom_holds(kind, player_id)),
            None => false,
        }
    }

    /// The resolution evaluation: every player and object reference of the
    /// shared resolvers.
    pub(super) fn state_condition_atom_at_resolution(
        &self,
        condition: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(condition) {
            Some(OBJECT_IN_ZONE) => self
                .condition_object_instance(&condition["object"], stack_object, bindings, decisions)
                .is_some_and(|instance_id| {
                    self.instance_in_zones(&instance_id, &condition["zones"])
                }),
            Some(OBJECT_WAS_CAST) => {
                let caster = condition
                    .get("caster")
                    .and_then(|caster| self.resolve_player(caster, stack_object, bindings));
                self.condition_object_instance(
                    &condition["object"],
                    stack_object,
                    bindings,
                    decisions,
                )
                .is_some_and(|instance_id| {
                    self.object_was_cast(&instance_id, condition, caster.as_deref())
                })
            }
            Some(TOP_CARD) => self
                .resolve_player(&condition["player"], stack_object, bindings)
                .is_some_and(|player_id| self.top_card_matches(condition, &player_id)),
            Some(MOST_COMMON_COLOR) => self.color_is_most_common(condition),
            Some(FIRST_TURN_OF_GAME) => self.state.turn_number == 1,
            // A resolving spell reads its own cast decisions (a copy carries
            // the original's choices, CR 707.10); an ability reads the
            // record its source permanent keeps.
            Some(CAST_CHOICE) => {
                if stack_object_is_spell(stack_object) {
                    cast_events::cast_choice_flag(condition).is_some_and(|flag| {
                        self.cast_choice_flags(
                            &stack_object.card.definition,
                            &stack_object.decisions,
                        )
                        .contains(&flag)
                    })
                } else {
                    self.source_cast_choice_recorded(condition, &stack_object.card)
                }
            }
            Some(SPELL_CAST_ORDINAL) => {
                // The resolving spell's own record, or the record the
                // permanent source of a resolving ability keeps.
                let spell = if value_kind(&condition["spell"]) != Some("self") {
                    event_history::OrdinalSpell::Observed
                } else if stack_object_is_spell(stack_object) {
                    event_history::OrdinalSpell::Recorded(
                        self.stack_object_cast_record(&stack_object.id),
                    )
                } else {
                    event_history::OrdinalSpell::Recorded(self.own_cast_record(&stack_object.card))
                };
                self.spell_cast_ordinal_holds(condition, decisions, spell)
            }
            Some(RING_BEARER_CHOSEN) => self
                .resolve_player(&condition["player"], stack_object, bindings)
                .is_some_and(|player_id| {
                    self.ring_bearer_chosen(
                        condition,
                        &player_id,
                        Some(stack_object.card.instance_id.as_str()),
                    )
                }),
            Some(PLAYER_IS_OPPONENT_OF) => self
                .resolve_player(&condition["player"], stack_object, bindings)
                .zip(self.resolve_player(&condition["of"], stack_object, bindings))
                .is_some_and(|(player_id, of)| self.players_are_opponents(&player_id, &of)),
            Some(kind) => self
                .resolve_player(&condition["player"], stack_object, bindings)
                .is_some_and(|player_id| self.player_state_atom_holds(kind, &player_id)),
            None => false,
        }
    }

    /// The one object an `objectInZone` atom names at resolution, if any.
    fn condition_object_instance(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<String> {
        match value_kind(reference) {
            Some("self" | "abilitySource") => Some(stack_object.card.instance_id.clone()),
            Some("observedEventObject") => self
                .resolve_observed_event_permanent(reference, stack_object)
                .ok()
                .flatten(),
            Some("boundObjects" | "decisionResult") => {
                let objects = self
                    .resolve_runtime_object_ids_checked(
                        reference,
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .ok()?;
                match objects.as_slice() {
                    [instance_id] => Some(instance_id.clone()),
                    _ => None,
                }
            }
            _ => match self.resolve_target(reference, stack_object, bindings)? {
                TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                    Some(instance_id)
                }
                TargetRef::StackObject { stack_id } => self
                    .state
                    .stack
                    .iter()
                    .find(|object| object.id == stack_id)
                    .map(|object| object.card.instance_id.clone()),
                TargetRef::Player { .. } => None,
            },
        }
    }
}
