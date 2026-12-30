//! Hidden-information visibility grants (CR 708.5, 401.2). A face-down
//! permanent's controller may look at it at any time; any other player sees
//! its front face only when an effect lets them look at it. A look is one
//! viewer's knowledge of one object incarnation, recorded as a
//! `knownFaceDownPermanent` modifier; it never reveals the object to the
//! other players and it ends when the permanent is no longer that face-down
//! object (turned face up, or left the battlefield: CR 400.7, 708.8).
use super::*;

/// `lookAtFaceDownPermanents`: the objects looked at and the viewer.
pub(super) fn look_at_face_down_supported(effect: &Value) -> bool {
    singular_player_reference_supported(&effect["viewer"])
        && (target_reference_supported(&effect["objects"])
            || object_expression_supported(&effect["objects"]))
}

/// `lookAtFaceDownAnyTime` (static, CR 708.5): the source's controller may
/// look at the face-down permanents of a static battlefield selector.
pub(super) fn face_down_look_modifier_supported(modifier: &Value) -> bool {
    // The holder is the source's controller, written either way.
    (value_kind(&modifier["player"]) == Some("abilityController")
        || (value_kind(&modifier["player"]) == Some("controllerOf")
            && value_kind(&modifier["player"]["object"]) == Some("self")))
        && static_object_selector_supported(&modifier["objects"])
}

/// `grantCardVisibility`: a viewer may look at bound hidden cards (a
/// face-down exiled card, CR 406.3) for a window the runtime can end.
pub(super) fn grant_card_visibility_supported(effect: &Value) -> bool {
    singular_player_reference_supported(&effect["viewer"])
        && permission_card_reference_supported(&effect["cards"])
        && match value_kind(&effect["duration"]) {
            Some("whileInExile" | "untilEndOfCurrentTurn") => true,
            Some("untilEndOfNextTurn") => {
                singular_player_reference_supported(&effect["duration"]["player"])
            }
            _ => false,
        }
}

/// `lookAtCards`: a viewer looks at the hidden cards of an object
/// expression (CR 401.2, 402.3, 406.3) once, while the effect resolves.
pub(super) fn look_at_cards_supported(effect: &Value) -> bool {
    singular_player_reference_supported(&effect["viewer"])
        && object_expression_supported(&effect["cards"])
}

/// The `cardVisibility` grant kind: which cards one viewer sees and for how
/// long. A grant `whileResolving` ends when the stack object that made it
/// finishes resolving.
pub(crate) const CARD_VISIBILITY: &str = "cardVisibility";

/// The resolution binding naming the owner of the library a card choice
/// searched. Its `@` keeps it apart from every binding the IR declares.
pub(super) const SEARCHED_LIBRARY_OWNER: &str = "@searchedLibraryOwner";

/// The hidden zones (`hand`, `library`) a card choice draws its candidates
/// from, with the player whose zone it is: `candidates.zone` of a `cards`
/// candidate set, and every `cardsInZone` set under `from` (a union of
/// zones, as Surgical Extraction searches graveyard, hand and library).
pub(super) fn searched_hidden_zone_references(effect: &Value) -> Vec<&Value> {
    fn collect<'a>(value: &'a Value, zones: &mut Vec<&'a Value>) {
        match value {
            Value::Object(object) => {
                if object.get("kind").and_then(Value::as_str) == Some("cardsInZone")
                    && let Some(zone) = object.get("zone")
                    && matches!(value_kind(zone), Some("hand" | "library"))
                {
                    zones.push(zone);
                }
                object.values().for_each(|child| collect(child, zones));
            }
            Value::Array(items) => items.iter().for_each(|child| collect(child, zones)),
            _ => {}
        }
    }
    let mut zones = Vec::new();
    if value_kind(&effect["candidates"]) == Some("cards")
        && matches!(
            value_kind(&effect["candidates"]["zone"]),
            Some("hand" | "library")
        )
    {
        zones.push(&effect["candidates"]["zone"]);
    }
    collect(&effect["from"], &mut zones);
    zones
}

impl GameEngine {
    /// CR 701.19a, 401.2, 402.3: a player who searches another player's
    /// hand or library looks at every card in it, not only the ones that
    /// can be chosen. Each such zone becomes visible to the chooser, and to
    /// nobody else, while the effect resolves; the grant names the cards,
    /// the viewer and the duration, so a client draws them face up without
    /// knowing the card. Returns whether any zone was opened.
    pub(super) fn grant_searched_zone_visibility(
        &mut self,
        effect: &Value,
        chooser: &str,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> bool {
        let mut opened = false;
        let mut seen = BTreeSet::new();
        for zone in searched_hidden_zone_references(effect) {
            let owner = match zone.get("player") {
                Some(player) => self.resolve_player(player, stack_object, bindings),
                None => Some(chooser.to_string()),
            };
            let Some(owner) = owner else { continue };
            let Some(zone_kind) = value_kind(zone) else {
                continue;
            };
            if owner == chooser || !seen.insert((owner.clone(), zone_kind.to_string())) {
                continue;
            }
            let Ok(player_index) = self.player_index(&owner) else {
                continue;
            };
            let player = &self.state.players[player_index];
            let cards = match zone_kind {
                "hand" => &player.hand,
                _ => &player.library,
            };
            let card_instance_ids = cards
                .iter()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            // A hand card the searcher saw stays known to it while it stays
            // in that hand (`knownHandCards`); a library is shuffled after a
            // search, so what was seen there tells nothing once it resolves.
            if zone_kind == "hand" {
                for instance_id in &card_instance_ids {
                    self.remember_known_hand_card(&owner, chooser, instance_id);
                }
            }
            self.state.rule_modifiers.push(json!({
                "kind": CARD_VISIBILITY,
                "viewerId": chooser,
                "playerId": owner,
                "zone": zone_kind,
                "cardInstanceIds": card_instance_ids,
                "reason": "search",
                "sourceCardInstanceId": stack_object.card.instance_id,
                "stackObjectId": stack_object.id,
                "duration": { "kind": "whileResolving" },
            }));
            opened = true;
        }
        opened
    }

    /// Remembers, for the rest of the resolution, whose library a card
    /// choice searched, so the record of the search (`recordLibrarySearch`)
    /// names it: Surgical Extraction's caster searches its target's owner's
    /// library, a tutor its own (CR 701.23a).
    pub(super) fn remember_searched_library_owner(
        &self,
        effect: &Value,
        chooser: &str,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) {
        let owner = searched_hidden_zone_references(effect)
            .into_iter()
            .filter(|zone| value_kind(zone) == Some("library"))
            .find_map(|zone| match zone.get("player") {
                Some(player) => self.resolve_player(player, stack_object, bindings),
                None => Some(chooser.to_string()),
            });
        if let Some(owner) = owner {
            bindings.insert(
                SEARCHED_LIBRARY_OWNER.to_string(),
                RuntimeBinding::Player(owner),
            );
        }
    }

    /// Whether `viewer` holds a search grant made by `stack_object_id`.
    pub(in crate::engine) fn has_resolution_visibility(
        &self,
        viewer: &str,
        stack_object_id: &str,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(CARD_VISIBILITY)
                && modifier["viewerId"].as_str() == Some(viewer)
                && modifier["stackObjectId"].as_str() == Some(stack_object_id)
        })
    }

    /// The end of a resolution ends every `whileResolving` grant: the
    /// searched cards are hidden again (CR 401.2, 402.3).
    pub(in crate::engine) fn end_resolution_visibility(&mut self) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some(CARD_VISIBILITY)
                || value_kind(&modifier["duration"]) != Some("whileResolving")
        });
    }

    /// `look at CARDS` (CR 401.2, 402.3, 406.3): the viewer learns each
    /// named card in the zone it is in now. A hand card becomes a known hand
    /// card of that viewer; a face-down exiled card a known hidden card. The
    /// knowledge is of that object only: a card that changes zones is a new
    /// object (CR 400.7). Public cards need no grant. Nothing is revealed to
    /// any other player.
    pub(super) fn look_at_cards(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let Some(viewer) = self.resolve_player(&effect["viewer"], stack_object, bindings) else {
            return Ok(());
        };
        let cards = self
            .resolve_runtime_object_ids(&effect["cards"], stack_object, bindings, decisions)
            .unwrap_or_default();
        let mut looked = Vec::new();
        for instance_id in cards {
            match self.card_outside_battlefield_zone(&instance_id) {
                Some("hand") => {
                    let Some(owner) = self
                        .card_zone_owner_id(&instance_id, "hand")
                        .map(ToOwned::to_owned)
                    else {
                        continue;
                    };
                    if owner != viewer {
                        self.remember_known_hand_card(&owner, &viewer, &instance_id);
                    }
                }
                Some("exile")
                    if !self.state.rule_modifiers.iter().any(|modifier| {
                        value_kind(modifier) == Some("knownHiddenCard")
                            && modifier["viewerId"].as_str() == Some(viewer.as_str())
                            && modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                            && modifier["expiresAfterTurn"].is_null()
                    }) =>
                {
                    self.state.rule_modifiers.push(json!({
                        "kind": "knownHiddenCard",
                        "viewerId": viewer,
                        "cardInstanceId": instance_id,
                        "zone": "exile",
                        "sourceCardInstanceId": stack_object.card.instance_id,
                    }));
                }
                Some(_) => {}
                None => continue,
            }
            looked.push(instance_id);
        }
        self.record_event(
            "cardsLookedAt",
            Some(viewer),
            Some(stack_object.card.instance_id.clone()),
            json!({ "cardIds": looked, "count": looked.len() }),
        );
        Ok(())
    }

    /// The cards a permission reference names: a bound collection, a
    /// decision result, or one declared or bound card.
    fn visibility_card_ids(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        if let Some(binding_id) = reference["binding"].as_str() {
            return bindings
                .get(binding_id)
                .and_then(|binding| match binding {
                    RuntimeBinding::Objects(objects) => Some(objects.clone()),
                    RuntimeBinding::Target(
                        TargetRef::Card { instance_id } | TargetRef::Permanent { instance_id },
                    ) => Some(vec![instance_id.clone()]),
                    _ => None,
                })
                .unwrap_or_default();
        }
        if value_kind(reference) == Some("decisionResult") {
            return reference["decisionId"]
                .as_str()
                .and_then(|decision_id| decisions.get(decision_id))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect();
        }
        match self.resolve_target(reference, stack_object, bindings) {
            Some(TargetRef::Card { instance_id }) => vec![instance_id],
            _ => Vec::new(),
        }
    }

    /// `you may look at [and play] CARDS WINDOW` (CR 406.3): the viewer
    /// learns each named card in the zone it is in now, for the window; a
    /// card that changes zones is a new object the grant does not follow
    /// (CR 400.7). Nothing is revealed to any other player.
    pub(super) fn grant_card_visibility(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let Some(viewer) = self.resolve_player(&effect["viewer"], stack_object, bindings) else {
            return Ok(());
        };
        let expires_after_turn = match value_kind(&effect["duration"]) {
            Some("untilEndOfCurrentTurn") => Some(self.state.turn_number),
            Some("untilEndOfNextTurn") => {
                let Some(player) =
                    self.resolve_player(&effect["duration"]["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                Some(
                    self.next_turn_number_for_player(&player)
                        .unwrap_or(self.state.turn_number),
                )
            }
            _ => None,
        };
        for instance_id in
            self.visibility_card_ids(&effect["cards"], stack_object, bindings, decisions)
        {
            let Some(zone) = self.card_outside_battlefield_zone(&instance_id) else {
                continue;
            };
            let mut grant = json!({
                "kind": "knownHiddenCard",
                "viewerId": viewer,
                "cardInstanceId": instance_id,
                "zone": zone,
                "sourceCardInstanceId": stack_object.card.instance_id,
            });
            if let Some(turn) = expires_after_turn {
                grant["expiresAfterTurn"] = Value::from(turn);
            }
            self.state.rule_modifiers.push(grant);
        }
        Ok(())
    }

    /// Whether `viewer` may see an exiled card's front face: a face-up
    /// exiled card is public (CR 406.3); a face-down one only through a
    /// visibility grant still in force for the card in that zone. The
    /// session projection reads the same state query.
    pub(super) fn exiled_card_visible_to(&self, viewer: &str, card: &CardInstance) -> bool {
        self.state.exiled_card_visible_to(viewer, card)
    }

    /// CR 406.3: a player instructed to look at a card and then exile it
    /// face down may continue to look at it while it remains in exile. A
    /// card moved face down from a library keeps the knowledge of every
    /// viewer who looked at it there (`knownLibraryCards`) as a grant for
    /// that card in exile; nobody else learns it.
    pub(in crate::engine) fn keep_library_knowledge_of_face_down_exile(
        &mut self,
        exiled_id: &str,
        source_card_instance_id: &str,
    ) {
        let viewers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("knownLibraryCards")
                    && modifier["cardInstanceIds"]
                        .as_array()
                        .is_some_and(|known| known.iter().any(|id| id.as_str() == Some(exiled_id)))
            })
            .filter_map(|modifier| modifier["viewerId"].as_str().map(ToOwned::to_owned))
            .collect::<BTreeSet<_>>();
        for viewer in viewers {
            self.state.rule_modifiers.push(json!({
                "kind": "knownHiddenCard",
                "viewerId": viewer,
                "cardInstanceId": exiled_id,
                "zone": "exile",
                "sourceCardInstanceId": source_card_instance_id,
            }));
        }
    }

    /// The battlefield permanents an object reference names, face down now.
    fn face_down_permanent_ids(
        &self,
        objects: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        let ids = if target_reference_supported(objects) {
            match self.resolve_target(objects, stack_object, bindings) {
                Some(TargetRef::Permanent { instance_id }) => vec![instance_id],
                _ => Vec::new(),
            }
        } else {
            self.resolve_runtime_object_ids(objects, stack_object, bindings, decisions)
                .unwrap_or_default()
        };
        ids.into_iter()
            .filter(|instance_id| self.permanent_is_face_down(instance_id))
            .collect()
    }

    fn permanent_is_face_down(&self, instance_id: &str) -> bool {
        self.permanent_position(instance_id)
            .is_some_and(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index]
                    .flags
                    .get("faceDown")
                    == Some(&true)
            })
    }

    /// `look at target face-down creature` (CR 708.5): the viewer learns
    /// each named face-down permanent; nothing is revealed to anyone else.
    /// A permanent that is no longer face down shows nothing hidden.
    pub(super) fn look_at_face_down_permanents(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        self.forget_stale_face_down_looks();
        let Some(viewer) = self.resolve_player(&effect["viewer"], stack_object, bindings) else {
            return Ok(());
        };
        for instance_id in
            self.face_down_permanent_ids(&effect["objects"], stack_object, bindings, decisions)
        {
            let known = self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("knownFaceDownPermanent")
                    && modifier["viewerId"].as_str() == Some(viewer.as_str())
                    && modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
            });
            if !known {
                self.state.rule_modifiers.push(json!({
                    "kind": "knownFaceDownPermanent",
                    "viewerId": viewer,
                    "cardInstanceId": instance_id,
                }));
            }
            self.record_event(
                "faceDownPermanentLookedAt",
                Some(viewer.clone()),
                Some(instance_id),
                json!({ "sourceCardInstanceId": stack_object.card.instance_id }),
            );
        }
        Ok(())
    }

    /// Whether `viewer` may see the front face of a face-down permanent:
    /// its controller always (CR 708.5), another player only through a
    /// recorded look at this same face-down object. A permanent that is not
    /// face down (or not on the battlefield) hides nothing here.
    pub(super) fn face_down_permanent_visible_to(&self, viewer: &str, instance_id: &str) -> bool {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return false;
        };
        let permanent = &self.state.players[player_index].battlefield[card_index];
        if permanent.flags.get("faceDown") != Some(&true) {
            return true;
        }
        permanent.controller == viewer
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("knownFaceDownPermanent")
                    && modifier["viewerId"].as_str() == Some(viewer)
                    && modifier["cardInstanceId"].as_str() == Some(instance_id)
            })
            // `you may look at face-down creatures you don't control any
            // time`: a static grant of a permanent the viewer controls.
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("lookAtFaceDownAnyTime")
                        && source.controller == viewer
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                })
    }

    /// CR 400.7, 708.8: a look at a face-down permanent ends with that
    /// object (it turned face up or left the battlefield).
    pub(super) fn forget_stale_face_down_looks(&mut self) {
        let stale = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("knownFaceDownPermanent"))
            .filter_map(|modifier| modifier["cardInstanceId"].as_str())
            .filter(|instance_id| !self.permanent_is_face_down(instance_id))
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        if stale.is_empty() {
            return;
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("knownFaceDownPermanent")
                || !modifier["cardInstanceId"]
                    .as_str()
                    .is_some_and(|instance_id| stale.contains(instance_id))
        });
    }
}

#[cfg(test)]
#[path = "hidden_visibility_tests.rs"]
mod tests;
