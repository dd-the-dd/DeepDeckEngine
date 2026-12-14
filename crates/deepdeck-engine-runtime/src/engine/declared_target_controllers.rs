//! Target slots whose candidates are controlled by the controller of an
//! earlier target of the same declaration (`target creature an opponent
//! controls deals damage ... to another target creature that player
//! controls`).
//!
//! CR 601.2c: targets are chosen in order, so a later slot can name an
//! earlier slot's object. The candidate query carries the relation as
//! `controllerOf|ownerOf` of a `chosenTarget`; while the declaration is
//! enumerated the earlier target is a committed decision, and this module
//! resolves it to the player it names. A query that reads an undeclared or
//! ambiguous slot has no candidates: it is never read as "you control".
//!
//! A card slot of one player's zone reads the same relation as its zone's
//! player (`target artifact card in that player's graveyard`): the zone is
//! the one player the earlier single target names.
use super::*;
use std::borrow::Cow;

/// The earlier target slot a candidate controller reads, if it reads one:
/// the relation, the slot, and whether the slot is a set (`chosenTargets`).
fn declared_target_relation(candidates: &Value) -> Option<(&str, &str, bool)> {
    let controller = match value_kind(candidates) {
        Some("permanents") if candidates.get("resolvedControllerIds").is_none() => {
            candidates.get("controller")?
        }
        Some("cards") if candidates.get("resolvedZonePlayerId").is_none() => {
            candidates["zone"].get("player")?
        }
        _ => return None,
    };
    let relation = match value_kind(controller) {
        Some(relation @ ("controllerOf" | "ownerOf")) => relation,
        _ => return None,
    };
    let object = &controller["object"];
    let set = match value_kind(object) {
        Some("chosenTarget") => false,
        Some("chosenTargets") => true,
        _ => return None,
    };
    Some((relation, object["id"].as_str()?, set))
}

impl GameEngine {
    /// The player a committed single target names through `relation`: the
    /// controller or owner of the permanent, or a player target itself under
    /// `controllerOf` only (the shared player-reference reading of `that
    /// player` over a player slot). A player has no owner (CR 108.3): an
    /// `ownerOf` read of a player target names no player.
    fn declared_target_player(&self, relation: &str, target: &TargetRef) -> Option<String> {
        match target {
            TargetRef::Player { player_id } if relation == "controllerOf" => {
                Some(player_id.clone())
            }
            TargetRef::Permanent { instance_id } => {
                let (player_index, card_index) = self.permanent_position(instance_id)?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                Some(if relation == "ownerOf" {
                    permanent.owner.clone()
                } else {
                    permanent.controller.clone()
                })
            }
            _ => None,
        }
    }

    /// Binds a candidate controller that reads an earlier target of the
    /// declaration to the players its targets name (CR 601.2c). `None` when
    /// the slot is not committed yet, a single slot names more than one
    /// object, or a target names no player.
    pub(super) fn bind_declared_target_controllers<'a>(
        &self,
        candidates: Cow<'a, Value>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Cow<'a, Value>> {
        let Some((relation, slot, set)) = declared_target_relation(&candidates) else {
            return Some(candidates);
        };
        let targets = decisions.get(slot)?.as_array()?;
        if targets.is_empty() || (!set && targets.len() != 1) {
            return None;
        }
        let mut players = Vec::new();
        for target in targets {
            let target = serde_json::from_value::<TargetRef>(target.clone()).ok()?;
            let player = self.declared_target_player(relation, &target)?;
            if !players.contains(&player) {
                players.push(player);
            }
        }
        let mut bound = candidates.into_owned();
        if value_kind(&bound) == Some("cards") {
            // One zone of one player: a set naming several players names
            // no single zone.
            let [player] = players.as_slice() else {
                return None;
            };
            bound["resolvedZonePlayerId"] = json!(player);
        } else {
            bound["resolvedControllerIds"] = json!(players);
        }
        Some(Cow::Owned(bound))
    }

    /// `Choose two target creatures controlled by the same player. That
    /// player ...` (CR 108.4, 608.2c): the one controller every declared
    /// permanent of the slot `id` has, read live or as last known
    /// information once a permanent left the battlefield (CR 608.2h). The
    /// slot's `samePermanentController` constraint guarantees one player at
    /// declaration; when the declared permanents no longer share one
    /// controller (or none is left), the set names no player and `None` is
    /// returned instead of guessing.
    pub(in crate::engine) fn declared_set_controller(
        &self,
        id: &str,
        stack_object: &StackObject,
    ) -> Option<String> {
        let prefix = format!("{id}:");
        let mut controllers = Vec::<String>::new();
        for (target_id, target) in &stack_object.targets {
            if target_id != id && !target_id.starts_with(&prefix) {
                continue;
            }
            let TargetRef::Permanent { instance_id } = target else {
                return None;
            };
            let controller = match self.permanent_position(instance_id) {
                Some((player_index, card_index)) => self.state.players[player_index].battlefield
                    [card_index]
                    .controller
                    .clone(),
                None => self.departed_permanent_player(
                    object_relation_lki::ObjectPlayerRelation::Controller,
                    instance_id,
                )?,
            };
            if !controllers.contains(&controller) {
                controllers.push(controller);
            }
        }
        match controllers.as_slice() {
            [controller] => Some(controller.clone()),
            _ => None,
        }
    }
}
