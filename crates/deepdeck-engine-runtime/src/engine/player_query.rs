//! Checked player references/populations for shared query readers.
//! Zone holder, card owner, physical source controller and ability actor are
//! separate facts. A permanent target never becomes a player by coercion.
use super::*;

pub(super) fn reference_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("abilityController" | "controller" | "triggeringPlayer") => true,
        Some("controllerOf" | "controllerOfObject" | "ownerOf") => {
            player_reference_supported(reference)
        }
        Some("boundValue" | "chosenTarget") => {
            reference["id"].as_str().is_some_and(|id| !id.is_empty())
        }
        _ => false,
    }
}
pub(super) fn population_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("eachPlayer") => true,
        Some("opponentsOf" | "playersExcept") => reference_supported(&reference["player"]),
        _ => reference_supported(reference),
    }
}
pub(super) fn zone_holders_supported(zone: &Value) -> bool {
    match (zone.get("player"), zone.get("players")) {
        (Some(reference), None) => reference_supported(reference),
        (None, Some(reference)) => population_supported(reference),
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub(super) struct PlayerQueryContext<'a> {
    ability_actor: &'a str,
    physical_source: Option<&'a CardInstance>,
    runtime: Option<(&'a StackObject, &'a BTreeMap<String, RuntimeBinding>)>,
}
impl<'a> PlayerQueryContext<'a> {
    pub(super) fn runtime(
        source: &'a StackObject,
        bindings: &'a BTreeMap<String, RuntimeBinding>,
    ) -> Self {
        Self {
            ability_actor: &source.controller,
            physical_source: Some(&source.card),
            runtime: Some((source, bindings)),
        }
    }
    pub(super) fn source(
        ability_actor: &'a str,
        physical_source: Option<&'a CardInstance>,
    ) -> Self {
        Self {
            ability_actor,
            physical_source,
            runtime: None,
        }
    }
    pub(super) fn resolve_ref(
        self,
        engine: &GameEngine,
        reference: &Value,
    ) -> Result<String, EngineError> {
        let resolved = match value_kind(reference) {
            Some("abilityController" | "controller") => self.ability_actor.to_string(),
            Some("controllerOf")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                self.ability_actor.to_string()
            }
            Some("controllerOfObject")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                if let Some((source, bindings)) = self.runtime {
                    engine
                        .resolved_object_controller(&reference["object"], source, bindings)
                        .ok_or_else(|| {
                            EngineError::new("query.player: unresolved physical source controller")
                        })?
                } else {
                    self.physical_source
                        .ok_or_else(|| {
                            EngineError::new("query.player: missing physical source controller")
                        })?
                        .controller
                        .clone()
                }
            }
            Some("ownerOf")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                self.physical_source
                    .ok_or_else(|| EngineError::new("query.player: missing physical source owner"))?
                    .owner
                    .clone()
            }
            Some("controllerOf" | "controllerOfObject" | "ownerOf") => {
                let (source,bindings)=self.runtime.ok_or_else(||EngineError::new("query.player: object relation requires an explicit runtime binding context"))?;
                if !player_reference_supported(reference) {
                    return Err(EngineError::new(
                        "query.player: unsupported object relation",
                    ));
                }
                // An explicit relationship operation is not coercion of a
                // direct Player binding. Keep the established object service.
                engine
                    .resolve_player(reference, source, bindings)
                    .ok_or_else(|| EngineError::new("query.player: unresolved object relation"))?
            }
            Some("triggeringPlayer") => {
                let (source, bindings) = self.runtime.ok_or_else(|| {
                    EngineError::new("query.player: missing observed player context")
                })?;
                engine
                    .resolve_player(reference, source, bindings)
                    .ok_or_else(|| EngineError::new("query.player: unresolved observed player"))?
            }
            Some("boundValue") => {
                let id = reference["id"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("query.player: missing binding identifier"))?;
                let (_, bindings) = self
                    .runtime
                    .ok_or_else(|| EngineError::new("query.player: unresolved binding"))?;
                match bindings.get(id) {
                    Some(RuntimeBinding::Player(id))
                    | Some(RuntimeBinding::Target(TargetRef::Player { player_id: id })) => {
                        id.clone()
                    }
                    Some(_) => {
                        return Err(EngineError::new("query.player: binding is not a player"));
                    }
                    None => return Err(EngineError::new("query.player: unresolved binding")),
                }
            }
            Some("chosenTarget") => {
                let id = reference["id"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("query.player: missing target identifier"))?;
                let (source, _) = self
                    .runtime
                    .ok_or_else(|| EngineError::new("query.player: unresolved target binding"))?;
                let target = source
                    .targets
                    .get(id)
                    .ok_or_else(|| EngineError::new("query.player: unresolved target binding"))?;
                let TargetRef::Player { player_id } = target else {
                    return Err(EngineError::new(
                        "query.player: target binding is not a player",
                    ));
                };
                // Existing target declaration/longest-binding service remains
                // authoritative. This role intentionally requires a player-only
                // producer; mixed target domains are not silently narrowed.
                let has_producer = source
                    .ability_rule
                    .as_ref()
                    .map_or_else(
                        || {
                            source
                                .card
                                .definition
                                .printed_rules()
                                .iter()
                                .filter(|r| value_kind(r) == Some("spellAbility"))
                                .collect::<Vec<_>>()
                        },
                        |rule| vec![rule],
                    )
                    .iter()
                    .any(|rule| {
                        rule["declaration"]["decisions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|decision| {
                                value_kind(decision) == Some("chooseTargets")
                                    && value_kind(&decision["candidates"]) == Some("players")
                                    && decision["id"].as_str().is_some_and(|declaration_id| {
                                        target_legality::target_belongs_to_declaration(
                                            source,
                                            declaration_id,
                                            id,
                                        )
                                    })
                            })
                    });
                if !has_producer {
                    return Err(EngineError::new(
                        "query.player: missing declared player producer",
                    ));
                }
                match engine.target_was_legal_at_resolution_start(source, id) {
                    Some(true) => {}
                    Some(false) => {
                        return Err(EngineError::new(
                            "query.player: target is unavailable at resolution start",
                        ));
                    }
                    None => {
                        return Err(EngineError::new(
                            "query.player: missing target resolution context",
                        ));
                    }
                }
                player_id.clone()
            }
            // In particular, random choice, a bare graveyard target and a
            // fabricated player string are not player-reference producers.
            _ => {
                return Err(EngineError::new(
                    "query.player: unsupported checked player reference",
                ));
            }
        };
        engine.player_index(&resolved)?;
        Ok(resolved)
    }
    pub(super) fn resolve_population(
        self,
        engine: &GameEngine,
        reference: &Value,
    ) -> Result<Vec<String>, EngineError> {
        match value_kind(reference) {
            Some("eachPlayer") => Ok(engine
                .state
                .players
                .iter()
                .filter(|p| !p.has_lost)
                .map(|p| p.id.clone())
                .collect()),
            Some("opponentsOf" | "playersExcept") => {
                let except = self.resolve_ref(engine, &reference["player"])?;
                Ok(engine
                    .state
                    .players
                    .iter()
                    .filter(|p| !p.has_lost && p.id != except)
                    .map(|p| p.id.clone())
                    .collect())
            }
            _ => self.resolve_ref(engine, reference).map(|id| vec![id]),
        }
    }
    pub(super) fn zone_holders(
        self,
        engine: &GameEngine,
        zone: &Value,
    ) -> Result<Vec<String>, EngineError> {
        match (zone.get("player"), zone.get("players")) {
            (Some(_), Some(_)) => Err(EngineError::new(
                "query.zone: player and players are mutually exclusive",
            )),
            (Some(reference), None) => self.resolve_ref(engine, reference).map(|id| vec![id]),
            (None, Some(reference)) => self.resolve_population(engine, reference),
            (None, None) => Err(EngineError::new("query.zone: missing holder reference")),
        }
    }
}

/// Whether a base population is read relative to the ability controller
/// alone: every player, or every player but that controller.
fn controller_relative_base(players: &Value) -> bool {
    match value_kind(players) {
        Some("eachPlayer") => true,
        Some("opponentsOf" | "playersExcept") => {
            matches!(
                value_kind(&players["player"]),
                Some("abilityController" | "controller")
            ) || (value_kind(&players["player"]) == Some("controllerOf")
                && matches!(
                    value_kind(&players["player"]["object"]),
                    Some("self" | "abilitySource")
                ))
        }
        _ => false,
    }
}

/// A `filterPlayers` population a count reads relative to the ability
/// controller (CR 102.1-102.3): the member condition is the shared
/// `filterPlayers` contract; an excluded bound player or a superlative needs
/// bindings or every player's measure, which this count does not read.
pub(super) fn countable_population_supported(population: &Value) -> bool {
    value_kind(population) == Some("filterPlayers")
        && controller_relative_base(&population["players"])
        && population.get("except").is_none()
        && population.get("superlative").is_none()
        && (population.get("where").is_some() || population.get("comparedWithController").is_some())
        && super::effect_domains::player_designations::filtered_players_supported(population)
}

/// The member restriction fields one player is checked against (CR
/// 102.1-102.3, 115.1), shared by `filterPlayers` populations and player
/// target candidates:
///
/// ```text
/// where?:                  a condition about the member (`quantifiedPlayer`)
/// comparedWithController?: { operator, value, margin? }
///     value is one measure of the member (`quantifiedPlayer`); the member
///     holds when value(member) OPERATOR value(controller) + margin
/// ```
pub(super) const MEMBER_COMPARISON: &str = "comparedWithController";

/// `comparedWithController`: a comparison operator, one measure about the
/// member alone (no other player, no nested quantifier) that the shared
/// numeric evaluator supports, and an integer margin.
pub(super) fn member_comparison_supported(comparison: &Value) -> bool {
    let value = &comparison["value"];
    matches!(
        comparison["operator"].as_str(),
        Some(">" | "<" | ">=" | "<=" | "==")
    ) && value.is_object()
        && value_kind(value) != Some("quantifiedPlayer")
        && super::player_quantifier::names_only_the_quantified_player(value, 0)
        && numeric_expression_supported(&super::player_quantifier::bind_quantified_player(value))
        && comparison
            .get("margin")
            .is_none_or(|margin| integer_value(margin).is_some())
}

/// The restriction fields of a player target candidate set (`target
/// opponent who has more life than you`): optional, and when present one
/// of the member restrictions above, each supported.
pub(super) fn player_candidate_restriction_supported(candidates: &Value) -> bool {
    let Some(restriction) = candidates.get("memberRestriction") else {
        return true;
    };
    let condition = restriction.get("where");
    let comparison = restriction.get(MEMBER_COMPARISON);
    restriction.is_object()
        && (condition.is_some() || comparison.is_some())
        && restriction.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| key == "where" || key == MEMBER_COMPARISON)
        })
        && condition.is_none_or(|condition| {
            super::player_quantifier::names_only_the_quantified_player(condition, 0)
                && condition_supported(&super::player_quantifier::bind_quantified_player(condition))
        })
        && comparison.is_none_or(member_comparison_supported)
}

impl GameEngine {
    /// The number of living players of a controller-relative population
    /// satisfying its member restriction, each member read as the
    /// restriction's reference player (as `playerQuantifier` reads it).
    /// `None` for a shape outside `countable_population_supported`.
    pub(super) fn population_member_count(
        &self,
        population: &Value,
        controller_id: &str,
    ) -> Option<i32> {
        if !countable_population_supported(population) {
            return None;
        }
        let excludes_controller = value_kind(&population["players"]) != Some("eachPlayer");
        let mut count = 0_i32;
        for player in self.state.players.iter().filter(|player| !player.has_lost) {
            if excludes_controller && player.id == controller_id {
                continue;
            }
            if self.player_member_restriction_holds(
                population,
                &player.id,
                controller_id,
                &BTreeMap::new(),
                None,
            )? {
                count = count.checked_add(1)?;
            }
        }
        Some(count)
    }

    /// Whether `member` satisfies the member restriction fields of
    /// `restriction` (`where`, `comparedWithController`), with
    /// `controller_id` the ability's controller. A field absent from
    /// `restriction` holds; a comparison whose measure has no value is
    /// `None`, never a failed or passed restriction.
    pub(super) fn player_member_restriction_holds(
        &self,
        restriction: &Value,
        member: &str,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        source: Option<&CardInstance>,
    ) -> Option<bool> {
        if let Some(condition) = restriction.get("where") {
            let condition = super::player_quantifier::bind_quantified_player(condition);
            if !self.condition_value_with_source(&condition, member, decisions, source) {
                return Some(false);
            }
        }
        match restriction.get(MEMBER_COMPARISON) {
            None => Some(true),
            Some(comparison) => {
                self.player_compared_with_controller(comparison, member, controller_id, source)
            }
        }
    }

    /// CR 102.1: `value(member) OPERATOR value(controller) + margin`, both
    /// values read by the shared numeric evaluator with the measure's
    /// reference player bound to each player in turn.
    fn player_compared_with_controller(
        &self,
        comparison: &Value,
        member: &str,
        controller_id: &str,
        source: Option<&CardInstance>,
    ) -> Option<bool> {
        let measure = super::player_quantifier::bind_quantified_player(&comparison["value"]);
        let member_value = self.numeric_expression_with_source(&measure, member, source)?;
        let controller_value =
            self.numeric_expression_with_source(&measure, controller_id, source)?;
        let margin = match comparison.get("margin") {
            None => 0,
            Some(margin) => integer_value(margin)?,
        };
        let threshold = controller_value.checked_add(margin)?;
        Some(match comparison["operator"].as_str()? {
            ">" => member_value > threshold,
            "<" => member_value < threshold,
            ">=" => member_value >= threshold,
            "<=" => member_value <= threshold,
            "==" => member_value == threshold,
            _ => return None,
        })
    }

    /// Whether a player passes the member restriction of a player target
    /// candidate set (CR 115.1, 601.2c): read when targets are declared and
    /// again when the ability resolves (CR 608.2b), since both read the
    /// declaration's candidates. A restriction without a value excludes the
    /// player rather than admitting it.
    pub(super) fn player_target_candidate_admitted(
        &self,
        candidates: &Value,
        player_id: &str,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        candidates
            .get("memberRestriction")
            .is_none_or(|restriction| {
                self.player_member_restriction_holds(
                    restriction,
                    player_id,
                    controller_id,
                    decisions,
                    None,
                ) == Some(true)
            })
    }
}

#[cfg(test)]
#[path = "player_query_tests.rs"]
mod tests;

/// Whether a member's recorded count `recorded` satisfies the comparison a
/// `recordedMemberPlayers` population names against `value` (`who didn't
/// discard a nonland card this way`: fewer than one). `None` for an
/// unknown operator, so an unread comparison is never approximated.
pub(super) fn recorded_member_comparison(
    operator: &str,
    recorded: i32,
    value: i32,
) -> Option<bool> {
    Some(match operator {
        ">=" => recorded >= value,
        ">" => recorded > value,
        "<=" => recorded <= value,
        "<" => recorded < value,
        "==" => recorded == value,
        "!=" => recorded != value,
        _ => return None,
    })
}
