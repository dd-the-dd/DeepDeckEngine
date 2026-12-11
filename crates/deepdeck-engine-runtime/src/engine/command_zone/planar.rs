//! Planechase (CR 901): the planar decks, planeswalking (CR 701.31), the
//! planar die (CR 901.9) and phenomena (CR 312).

use super::*;

/// The faces of the planar die (CR 901.9): one planeswalker symbol, one
/// chaos symbol, four blank faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::engine) enum PlanarDieFace {
    Planeswalk,
    Chaos,
    Blank,
}

impl PlanarDieFace {
    pub(in crate::engine) fn from_roll(roll: u32) -> Self {
        match roll {
            1 => Self::Planeswalk,
            2 => Self::Chaos,
            _ => Self::Blank,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Planeswalk => "planeswalk",
            Self::Chaos => "chaos",
            Self::Blank => "blank",
        }
    }
}

/// The inherent `Whenever you roll {PW}, planeswalk.` of a plane (CR 311.7).
fn inherent_planeswalking_rule() -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": {"kind": "self"},
        "event": {
            "kind": "planarDieRolled",
            "player": {"kind": "abilityController"},
            "result": "planeswalk",
        },
        "effects": [{"kind": "planeswalk", "player": {"kind": "planarController"}}],
    })
}

impl GameEngine {
    /// The planar controller (CR 901.6): the active player, while a planar
    /// deck is in the game.
    pub(in crate::engine) fn planar_controller_id(&self) -> Option<String> {
        let variants = &self.state.command_zone_variants;
        if variants.planar_decks.is_empty() && variants.face_up_planar_cards.is_empty() {
            return None;
        }
        self.state
            .players
            .get(self.state.active_player)
            .map(|player| player.id.clone())
    }

    /// The planar deck a player turns the next card from: their own, else
    /// the first other nonempty planar deck in seat order after them (a
    /// shared planar deck, CR 901.15).
    fn planar_deck_index_for(&self, player_id: &str) -> Option<usize> {
        let decks = &self.state.command_zone_variants.planar_decks;
        decks
            .iter()
            .position(|deck| deck.owner_id == player_id && !deck.cards.is_empty())
            .or_else(|| {
                let seat = self
                    .state
                    .players
                    .iter()
                    .position(|player| player.id == player_id)?;
                (1..=self.state.players.len())
                    .map(|offset| {
                        &self.state.players[(seat + offset) % self.state.players.len()].id
                    })
                    .find_map(|owner| {
                        decks
                            .iter()
                            .position(|deck| &deck.owner_id == owner && !deck.cards.is_empty())
                    })
            })
    }

    /// Puts a planar card on the bottom of its owner's planar deck, face
    /// down: a new object without counters or designations (CR 400.7).
    fn put_planar_card_on_bottom(&mut self, card: CardInstance) {
        let fresh = card_instance(
            &card.owner,
            card.printed_definition.as_ref().unwrap_or(&card.definition),
            0,
        );
        let mut card = CardInstance {
            instance_id: card.instance_id,
            ..fresh
        };
        // CR 400.7: the card on the bottom is a new object; nothing that
        // tracked the face-up card (an ability on the stack, a link) finds
        // it again.
        if let Err(error) = self.assign_new_object_incarnation(&mut card) {
            debug_assert!(
                false,
                "a fresh variant card takes an incarnation: {error:?}"
            );
        }
        let decks = &mut self.state.command_zone_variants.planar_decks;
        match decks.iter_mut().find(|deck| deck.owner_id == card.owner) {
            Some(deck) => deck.cards.push(card),
            None => decks.push(VariantDeck {
                owner_id: card.owner.clone(),
                cards: vec![card],
            }),
        }
    }

    /// CR 901.5: the starting player turns the top card of their planar
    /// deck face up; a phenomenon goes to the bottom and the next card is
    /// turned up, until a plane is face up. This is not planeswalking: no
    /// `planeswalk to` ability triggers.
    pub(super) fn turn_up_starting_plane(&mut self) {
        let Some(player_id) = self
            .state
            .players
            .get(self.state.active_player)
            .map(|player| player.id.clone())
        else {
            return;
        };
        let Some(deck_index) = self.planar_deck_index_for(&player_id) else {
            return;
        };
        let size = self.state.command_zone_variants.planar_decks[deck_index]
            .cards
            .len();
        for _ in 0..size {
            let card = self.state.command_zone_variants.planar_decks[deck_index]
                .cards
                .remove(0);
            if variant_card_class(&card.definition) == Some(VariantCardClass::Plane) {
                let mut card = card;
                card.controller = player_id.clone();
                self.record_event(
                    "planeTurnedFaceUp",
                    Some(player_id.clone()),
                    Some(card.instance_id.clone()),
                    json!({"starting": true}),
                );
                self.state
                    .command_zone_variants
                    .face_up_planar_cards
                    .push(card);
                return;
            }
            self.state.command_zone_variants.planar_decks[deck_index]
                .cards
                .push(card);
        }
    }

    /// CR 701.31, 901.10: the planar controller turns each face-up planar
    /// card face down and puts it on the bottom of its owner's planar deck,
    /// then turns up the top card of their planar deck. `planeswalk away
    /// from` abilities look back at the cards that left (CR 603.10a); `to`
    /// and `encounter` abilities trigger for the card turned up, after them.
    pub(in crate::engine) fn planeswalk(&mut self, player_id: &str) {
        let Some(deck_index) = self.planar_deck_index_for(player_id) else {
            return;
        };
        let leaving_ids = self
            .state
            .command_zone_variants
            .face_up_planar_cards
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let sources = self.command_zone_sources();
        let away = self.command_zone_event_triggers(&sources, |source, event| {
            value_kind(event) == Some("planeswalked")
                && event["direction"] == "awayFrom"
                && leaving_ids.contains(&source.instance_id)
                && self.event_player_reference_matches(&event["player"], source, player_id)
        });
        for card in std::mem::take(&mut self.state.command_zone_variants.face_up_planar_cards) {
            self.record_event(
                "planeswalkedAwayFrom",
                Some(player_id.to_string()),
                Some(card.instance_id.clone()),
                json!({}),
            );
            self.put_planar_card_on_bottom(card);
        }
        let mut card = self.state.command_zone_variants.planar_decks[deck_index]
            .cards
            .remove(0);
        card.controller = player_id.to_string();
        let phenomenon = variant_card_class(&card.definition) == Some(VariantCardClass::Phenomenon);
        let arrived_id = card.instance_id.clone();
        self.record_event(
            if phenomenon {
                "phenomenonEncountered"
            } else {
                "planeswalkedTo"
            },
            Some(player_id.to_string()),
            Some(arrived_id.clone()),
            json!({}),
        );
        self.state
            .command_zone_variants
            .face_up_planar_cards
            .push(card);
        let decisions = BTreeMap::from([(
            "triggeringPlayerId".to_string(),
            Value::String(player_id.to_string()),
        )]);
        self.publish_command_zone_event_triggers(away, decisions.clone());
        let sources = self.command_zone_sources();
        let arrival = self.command_zone_event_triggers(&sources, |source, event| {
            source.instance_id == arrived_id
                && self.event_player_reference_matches(&event["player"], source, player_id)
                && if phenomenon {
                    value_kind(event) == Some("phenomenonEncountered")
                } else {
                    value_kind(event) == Some("planeswalked") && event["direction"] == "to"
                }
        });
        self.publish_command_zone_event_triggers(arrival, decisions);
    }

    /// The mana cost of the next planar die roll this turn (CR 901.9: one
    /// generic mana for each previous roll this turn).
    pub(in crate::engine) fn planar_die_roll_cost(&self) -> String {
        format!(
            "{{{}}}",
            self.state
                .command_zone_variants
                .planar_die_rolls_this_turn(self.state.turn_number)
        )
    }

    /// Whether `player_index` may roll the planar die now (CR 901.9: the
    /// active player, in a main phase, with an empty stack).
    pub(in crate::engine) fn planar_die_roll_allowed(&self, player_index: usize) -> bool {
        player_index == self.state.active_player
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            )
            && self.state.stack.is_empty()
            && !self.state.command_zone_variants.planar_decks.is_empty()
    }

    /// Rolls the planar die for `player_id` and applies its face (CR
    /// 901.9a-c): `Whenever you roll the planar die` triggers, a chaos face
    /// triggers every face-up plane's chaos ability, a planeswalker face
    /// triggers each face-up plane's planeswalking ability.
    pub(in crate::engine) fn roll_planar_die(&mut self, player_id: &str) -> PlanarDieFace {
        let turn_number = self.state.turn_number;
        let count = self
            .state
            .command_zone_variants
            .planar_die_rolls_this_turn(turn_number)
            + 1;
        self.state.command_zone_variants.planar_die_rolls =
            Some(deepdeck_engine_state::PlanarDieRolls { turn_number, count });
        let face = PlanarDieFace::from_roll(self.rng.gen_range(1..=6));
        self.apply_planar_die_face(player_id, face);
        face
    }

    /// Publishes one planar die result (`roll_planar_die`).
    pub(in crate::engine) fn apply_planar_die_face(
        &mut self,
        player_id: &str,
        face: PlanarDieFace,
    ) {
        self.record_event(
            "planarDieRolled",
            Some(player_id.to_string()),
            None,
            json!({"result": face.name()}),
        );
        let sources = self.command_zone_sources();
        let mut triggers = self.command_zone_event_triggers(&sources, |source, event| {
            value_kind(event) == Some("planarDieRolled")
                && self.event_player_reference_matches(&event["player"], source, player_id)
        });
        if face == PlanarDieFace::Chaos {
            self.record_event("chaosEnsued", Some(player_id.to_string()), None, json!({}));
            triggers.extend(self.command_zone_event_triggers(&sources, |source, event| {
                value_kind(event) == Some("chaosEnsued")
                    && variant_card_class(&source.definition) == Some(VariantCardClass::Plane)
            }));
        }
        if face == PlanarDieFace::Planeswalk {
            triggers.extend(self.inherent_planeswalking_triggers(player_id));
        }
        let decisions = BTreeMap::from([(
            "triggeringPlayerId".to_string(),
            Value::String(player_id.to_string()),
        )]);
        self.publish_command_zone_event_triggers(triggers, decisions);
    }

    /// CR 311.7, 901.9c: each face-up plane has the inherent triggered
    /// ability `Whenever you roll {PW}, planeswalk.` Its controller is the
    /// planar controller, so it triggers only on that player's roll; it goes
    /// on the stack with the roll's other triggers and planeswalks only when
    /// it resolves (CR 603.3).
    fn inherent_planeswalking_triggers(&self, roller_id: &str) -> Vec<(CardInstance, Value)> {
        let Some(controller) = self
            .planar_controller_id()
            .filter(|controller| controller == roller_id)
        else {
            return Vec::new();
        };
        self.state
            .command_zone_variants
            .face_up_planar_cards
            .iter()
            .filter(|card| variant_card_class(&card.definition) == Some(VariantCardClass::Plane))
            .map(|card| {
                let mut source = card.clone();
                source.controller = controller.clone();
                (source, inherent_planeswalking_rule())
            })
            .collect()
    }

    /// CR 704.6f (312.7): a face-up phenomenon that is not the source of a
    /// triggered ability on the stack makes the planar controller
    /// planeswalk.
    pub(super) fn planeswalk_away_from_resolved_phenomena(&mut self) {
        let resolved = self
            .state
            .command_zone_variants
            .face_up_planar_cards
            .iter()
            .any(|card| {
                variant_card_class(&card.definition) == Some(VariantCardClass::Phenomenon)
                    && !self.source_ability_on_stack(&card.instance_id)
            });
        // A planar deck without any plane would only turn phenomena up
        // again; planeswalking needs a plane to arrive at (CR 901.3).
        let plane_available = self
            .state
            .command_zone_variants
            .planar_decks
            .iter()
            .flat_map(|deck| deck.cards.iter())
            .any(|card| variant_card_class(&card.definition) == Some(VariantCardClass::Plane));
        if resolved
            && plane_available
            && let Some(player_id) = self.planar_controller_id()
        {
            self.planeswalk(&player_id);
        }
    }
}
