//! Archenemy (CR 904): scheme decks, setting schemes in motion (CR 701.32),
//! ongoing schemes (CR 904.11) and abandoning them (CR 701.33).

use super::*;

impl GameEngine {
    /// CR 904.9: as the archenemy's precombat main phase begins, they set
    /// the top card of their scheme deck in motion (a turn-based action).
    pub(in crate::engine) fn set_archenemy_scheme_in_motion(&mut self) {
        let Some(player_id) = self
            .state
            .players
            .get(self.state.active_player)
            .map(|player| player.id.clone())
        else {
            return;
        };
        let Some(deck) = self
            .state
            .command_zone_variants
            .scheme_decks
            .iter_mut()
            .find(|deck| deck.owner_id == player_id && !deck.cards.is_empty())
        else {
            return;
        };
        let card = deck.cards.remove(0);
        self.set_scheme_in_motion(&player_id, card);
    }

    /// CR 701.32a: the scheme is turned face up (its owner controls it, CR
    /// 314.5) and its `When you set this scheme in motion` abilities
    /// trigger, with every face-up scheme's `Whenever you set a scheme in
    /// motion` ability whose filter the scheme matches.
    fn set_scheme_in_motion(&mut self, player_id: &str, mut card: CardInstance) {
        card.controller = card.owner.clone();
        let scheme_id = card.instance_id.clone();
        self.state.command_zone_variants.face_up_schemes.push(card);
        self.publish_scheme_set_in_motion(player_id, &scheme_id);
    }

    /// Records the scheme set in motion and puts the abilities it triggers on
    /// the stack, each naming the scheme as `that scheme` (CR 701.32b).
    fn publish_scheme_set_in_motion(&mut self, player_id: &str, scheme_id: &str) {
        let Some(scheme) = self
            .state
            .command_zone_variants
            .face_up_schemes
            .iter()
            .find(|card| card.instance_id == scheme_id)
            .cloned()
        else {
            return;
        };
        let ongoing =
            variant_card_class(&scheme.definition) == Some(VariantCardClass::OngoingScheme);
        self.record_event(
            "schemeSetInMotion",
            Some(player_id.to_string()),
            Some(scheme_id.to_string()),
            json!({"ongoing": ongoing}),
        );
        let sources = self.command_zone_sources();
        let triggers = self.command_zone_event_triggers(&sources, |source, event| {
            value_kind(event) == Some("schemeSetInMotion")
                && self.event_player_reference_matches(&event["player"], source, player_id)
                && match event.get("object") {
                    Some(_) => source.instance_id == scheme_id,
                    None => event["ongoing"]
                        .as_bool()
                        .is_none_or(|filter| filter == ongoing),
                }
        });
        let decisions = BTreeMap::from([
            (
                "triggeringPlayerId".to_string(),
                Value::String(player_id.to_string()),
            ),
            (
                TRIGGERING_SCHEME_DECISION.to_string(),
                Value::String(scheme_id.to_string()),
            ),
        ]);
        self.publish_command_zone_event_triggers(triggers, decisions);
    }

    /// CR 701.32b: `set that scheme in motion again` sets the face-up scheme
    /// in motion once more; a scheme that is no longer face up is not.
    pub(super) fn set_face_up_scheme_in_motion_again(&mut self, scheme_id: &str) {
        let Some(owner) = self
            .state
            .command_zone_variants
            .face_up_schemes
            .iter()
            .find(|card| card.instance_id == scheme_id)
            .map(|card| card.owner.clone())
        else {
            return;
        };
        self.publish_scheme_set_in_motion(&owner, scheme_id);
    }

    /// Turns a face-up scheme face down on the bottom of its owner's scheme
    /// deck (CR 314.6, 701.33a), a new object (CR 400.7).
    fn put_scheme_on_bottom(&mut self, index: usize, event: &str) {
        let card = self
            .state
            .command_zone_variants
            .face_up_schemes
            .remove(index);
        self.record_event(
            event,
            Some(card.owner.clone()),
            Some(card.instance_id.clone()),
            json!({}),
        );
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
        let decks = &mut self.state.command_zone_variants.scheme_decks;
        match decks.iter_mut().find(|deck| deck.owner_id == card.owner) {
            Some(deck) => deck.cards.push(card),
            None => decks.push(VariantDeck {
                owner_id: card.owner.clone(),
                cards: vec![card],
            }),
        }
    }

    /// CR 701.33a: `abandon this scheme` turns the face-up source scheme
    /// face down on the bottom of its owner's scheme deck; a scheme no
    /// longer face up is not abandoned.
    pub(super) fn abandon_scheme(&mut self, scheme_id: &str) {
        if let Some(index) = self
            .state
            .command_zone_variants
            .face_up_schemes
            .iter()
            .position(|card| card.instance_id == scheme_id)
        {
            self.put_scheme_on_bottom(index, "schemeAbandoned");
        }
    }

    /// CR 704.6e (314.6): once no scheme's triggered ability is on the
    /// stack, each face-up non-ongoing scheme is turned face down on the
    /// bottom of its owner's scheme deck. Ongoing schemes stay until
    /// abandoned (CR 904.11).
    pub(super) fn turn_down_resolved_schemes(&mut self) {
        let schemes = &self.state.command_zone_variants.face_up_schemes;
        if schemes
            .iter()
            .any(|card| self.source_ability_on_stack(&card.instance_id))
        {
            return;
        }
        while let Some(index) = self
            .state
            .command_zone_variants
            .face_up_schemes
            .iter()
            .position(|card| variant_card_class(&card.definition) == Some(VariantCardClass::Scheme))
        {
            self.put_scheme_on_bottom(index, "schemeTurnedFaceDown");
        }
    }
}
