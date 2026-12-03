//! Reading the declarations of a card cast or played from a zone.

mod cost_expansions;
mod keyword_expansions;
mod spell_decisions;

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn read_card_declarations_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        use declaration_result::DeclarationReadFailure as Failure;

        let started = Instant::now();
        let mut assignments = vec![CastingDeclaration {
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
        }];
        if is_room_definition(card) {
            assignments = room_mana_costs(card)
                .iter()
                .enumerate()
                .map(|(door_index, _)| CastingDeclaration {
                    decisions: BTreeMap::from([("roomDoor".to_string(), Value::from(door_index))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                })
                .collect();
        }
        assignments =
            self.expand_mana_x_declarations(card, controller_id, assignments, resolve_budget)?;
        assignments =
            self.expand_delve_declarations(card, controller_id, casting_source, assignments)?;
        assignments =
            self.expand_kicker_declarations(card, controller_id, assignments, resolve_budget)?;
        assignments = self.expand_awaken_declarations(card, controller_id, assignments);
        assignments =
            self.expand_improvise_declarations(card, controller_id, casting_source, assignments)?;
        assignments =
            self.expand_convoke_declarations(card, controller_id, casting_source, assignments);
        assignments = self.expand_teamwork_declarations(card, controller_id, assignments);
        assignments = self.expand_offspring_declarations(card, assignments);
        assignments = self.expand_gift_declarations(card, controller_id, assignments);
        assignments = self.expand_sacrifice_creature_alternative_cost_declarations(
            card,
            controller_id,
            assignments,
        );
        assignments = self.expand_alternative_cost_declarations(card, controller_id, assignments);
        assignments =
            self.expand_alternative_object_declarations(controller_id, casting_source, assignments);
        assignments = self.expand_replicate_declarations(card, controller_id, assignments);
        assignments = self.expand_waterbend_declarations(card, assignments);
        assignments =
            self.expand_sacrifice_half_lands_declarations(card, controller_id, assignments);
        assignments =
            self.expand_conspire_declarations(card, controller_id, casting_source, assignments);
        assignments = self.expand_casualty_declarations(card, controller_id, assignments);
        assignments = self.expand_enchant_target_declarations(card, controller_id, assignments)?;
        assignments = self.expand_bestow_declarations(card, controller_id, assignments)?;
        assignments = self.expand_spell_ability_declarations(
            card,
            controller_id,
            assignments,
            resolve_budget,
        )?;
        assignments = self.expand_escalate_declarations(card, controller_id, assignments)?;
        assignments.retain(|assignment| {
            self.declared_x_is_legal_for_selected_casting_cost(
                card,
                controller_id,
                &assignment.decisions,
            ) && assignment.target_order.iter().all(|target_id| {
                let Some(target) = assignment.targets.get(target_id) else {
                    return false;
                };
                match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            !self.permanent_is_protected_from_card(permanent, card)
                                && !self.static_targeting_prohibited(
                                    permanent,
                                    controller_id,
                                    card,
                                    true,
                                )
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_hexproof_from_own_colors_against(
                                        permanent, card,
                                    ))
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_keyword(
                                        permanent,
                                        "protectionFromOpponents",
                                    ))
                                && (permanent.controller == controller_id
                                    || !self.temporary_hexproof_from_card_for_permanent(
                                        permanent, card,
                                    ))
                        })
                        .unwrap_or(true),
                    TargetRef::Player { player_id } => {
                        player_id == controller_id
                            || !self.temporary_hexproof_from_card_for_player(player_id, card)
                    }
                    TargetRef::Card { .. } | TargetRef::StackObject { .. } => true,
                }
            })
        });
        for assignment in &mut assignments {
            self.capture_declared_target_incarnations(assignment)
                .map_err(Failure::Capture)?;
        }
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(250) {
            eprintln!(
                "[engine-slow] declarations elapsedMs={} card={:?} controller={} count={}",
                elapsed.as_millis(),
                card.name,
                controller_id,
                assignments.len(),
            );
        }
        Ok(assignments)
    }
}
