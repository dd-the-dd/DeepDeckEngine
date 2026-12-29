//! Physical storage is not a Magic zone. A prepared source is read-only;
//! incarnation allocation belongs to the actual destination commitment.

use super::object_identity::{
    IdentityAssignment, ObjectIdentity, existing_object_identity_of, install_object_identities,
    object_identity_of, prepare_object_identities,
};
use super::{CardInstance, EngineError, GameEngine};

/// The recorded event kind of one card put into exile (CR 406.1).
const CARD_ENTERED_EXILE: &str = "cardEnteredExile";

pub(super) fn node_requires_checkpoint(value: &serde_json::Value) -> bool {
    matches!(
        super::value_kind(value),
        Some(
            "moveCards"
                | "moveCard"
                | "moveTargetCard"
                | "move"
                | "discardCards"
                | "discardHand"
                | "exileCardsFromHand"
                | "exileCards"
                | "exilePlayerGraveyard"
                | "exileChosenPlayersGraveyards"
                | "exileTogether"
                | "exileAbilitySourceFromGraveyard"
                | "exileTargetCards"
                | "moveTriggeringCardFromGraveyard"
                | "moveAbilitySourceToHand"
                | "returnLinkedExiledCardToHand"
                | "returnAbilitySourceFromGraveyard"
                | "moveTriggeringCard"
                | "drawCards"
                | "mill"
                | "counterSpell"
                | "counterStackObject"
                | "counterOpponentStackObjects"
                | "counterStackObjects"
                | "exileStackObjects"
                | "suspendStackItem"
                | "returnToOwnersHand"
                | "putPermanentOnOwnerLibrary"
                | "exileFromTopUntil"
                | "createCardCopy"
                | "conjureNamedCard"
                | "conjureCards"
        )
    )
}

pub(super) fn stack_requires_checkpoint(object: &super::StackObject) -> bool {
    super::stack_object_is_spell(object) && !super::is_spell_copy(&object.card)
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum ObjectZone {
    Library(String),
    Hand(String),
    Graveyard(String),
    Battlefield,
    Exile,
    Command,
    Stack,
    /// A card its owner keeps outside the game (CR 400.11). It is physical
    /// storage, not a game object: it has no incarnation until an effect
    /// brings it into the game, where it is admitted as a new object.
    OutsideGame(String),
}

impl ObjectZone {
    pub(super) fn owner(&self) -> Option<&str> {
        match self {
            Self::Library(owner)
            | Self::Hand(owner)
            | Self::Graveyard(owner)
            | Self::OutsideGame(owner) => Some(owner),
            Self::Battlefield | Self::Exile | Self::Command | Self::Stack => None,
        }
    }

    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Library(_) => "library",
            Self::Hand(_) => "hand",
            Self::Graveyard(_) => "graveyard",
            Self::Battlefield => "battlefield",
            Self::Exile => "exile",
            Self::Command => "commandZone",
            Self::Stack => "stack",
            Self::OutsideGame(_) => "outsideGame",
        }
    }

    pub(super) fn is_card_target_zone(&self) -> bool {
        // CR 400.11: cards outside the game are never targetable.
        !matches!(self, Self::Battlefield | Self::Stack | Self::OutsideGame(_))
    }
}

#[derive(Clone, Debug)]
pub(super) struct CardMovementSource {
    pub zone: ObjectZone,
    pub storage_player_id: String,
    pub identity: ObjectIdentity,
}

pub(super) struct OwnedMovementCard {
    pub source: CardMovementSource,
    pub card: CardInstance,
}

impl std::ops::Deref for OwnedMovementCard {
    type Target = CardInstance;

    fn deref(&self) -> &Self::Target {
        &self.card
    }
}

impl std::ops::DerefMut for OwnedMovementCard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.card
    }
}

/// Reordering is not a new-object instruction. The same-zone exceptions in
/// CR400.8-400.10 must be represented by the instruction, not by zone equality.
#[derive(Clone, Copy)]
pub(super) enum ObjectTransitionReason {
    Move,
    Reorder,
    Reexile,
    CommandNewObject,
}

impl GameEngine {
    pub(super) fn prepare_card_graveyard_destination(
        &self,
        instance_id: &str,
    ) -> Result<PreparedGraveyardDestination, EngineError> {
        self.prepare_card_graveyard_destination_with(instance_id, None)
    }

    pub(super) fn prepare_card_graveyard_destination_with(
        &self,
        instance_id: &str,
        provider: Option<&mut dyn super::DecisionProvider>,
    ) -> Result<PreparedGraveyardDestination, EngineError> {
        let source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("graveyard movement source is missing"))?;
        let card = if source.zone == ObjectZone::Battlefield {
            self.permanent_position(instance_id)
                .map(|(player, index)| &self.state.players[player].battlefield[index])
        } else {
            self.card_outside_battlefield(instance_id)
        }
        .ok_or_else(|| EngineError::new("prepared graveyard source disappeared"))?;
        let owner = self.player_index(&card.owner)?;
        self.prepare_graveyard_destination_with(owner, card, provider)
    }

    pub(super) fn take_zone_card_for_graveyard(
        &mut self,
        player_index: usize,
        zone: &str,
        card_index: usize,
    ) -> Result<(OwnedMovementCard, PreparedGraveyardDestination), EngineError> {
        self.take_zone_card_for_graveyard_with(player_index, zone, card_index, None)
    }

    pub(super) fn take_zone_card_for_graveyard_with(
        &mut self,
        player_index: usize,
        zone: &str,
        card_index: usize,
        provider: Option<&mut dyn super::DecisionProvider>,
    ) -> Result<(OwnedMovementCard, PreparedGraveyardDestination), EngineError> {
        let player = self
            .state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid graveyard movement source player"))?;
        let cards = match zone {
            "library" => &player.library,
            "hand" => &player.hand,
            "graveyard" => &player.graveyard,
            "exile" => &player.exile,
            "commandZone" => &player.command_zone,
            _ => {
                return Err(EngineError::new(
                    "unsupported graveyard movement source zone",
                ));
            }
        };
        let id = cards
            .get(card_index)
            .ok_or_else(|| EngineError::new("missing graveyard movement source slot"))?
            .instance_id
            .clone();
        let plan = self.prepare_card_graveyard_destination_with(&id, provider)?;
        Ok((
            self.take_zone_card_for_movement(player_index, zone, card_index)?,
            plan,
        ))
    }

    /// New physical carriers are admitted at construction/publication, never
    /// by a reference read or as recovery for an existing carrier.
    pub(super) fn admit_new_card_carrier(
        &mut self,
        card: &mut CardInstance,
    ) -> Result<(), EngineError> {
        let prepared = prepare_object_identities(
            self.state.battlefield_incarnation_sequence,
            &[&*card],
            IdentityAssignment::Admission,
        )?;
        install_object_identities(
            &mut self.state.battlefield_incarnation_sequence,
            &mut [card],
            prepared,
        )?;
        Ok(())
    }

    /// The parent owns the pop/stack lifecycle. This reads that authenticated
    /// carrier, not a zone lookup that could adopt a later same-ID object.
    pub(super) fn detached_spell_movement_source(
        &self,
        object: &super::StackObject,
    ) -> Result<CardMovementSource, EngineError> {
        if !stack_requires_checkpoint(object) {
            return Err(EngineError::new(
                "physical stack transition requires a noncopy spell",
            ));
        }
        if self
            .prepare_card_movement_source(&object.card.instance_id, None)?
            .is_some()
        {
            return Err(EngineError::new(
                "physical spell carrier is duplicated in a live zone",
            ));
        }
        self.player_index(&object.card.owner)?;
        Ok(CardMovementSource {
            zone: ObjectZone::Stack,
            storage_player_id: object.controller.clone(),
            identity: object_identity_of(&object.card)?,
        })
    }

    pub(super) fn prepare_stack_card_movement_source(
        &self,
        index: usize,
    ) -> Result<CardMovementSource, EngineError> {
        let object = self
            .state
            .stack
            .get(index)
            .ok_or_else(|| EngineError::new("missing stack movement source"))?;
        self.detached_spell_movement_source(object)
    }

    /// Narrow adapter for an already selected physical slot. It authenticates
    /// before removal and delegates extraction to the common source boundary.
    pub(super) fn take_zone_card_for_movement(
        &mut self,
        player_index: usize,
        zone: &str,
        card_index: usize,
    ) -> Result<OwnedMovementCard, EngineError> {
        let player = self
            .state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid movement source player"))?;
        let cards = match zone {
            "library" => &player.library,
            "hand" => &player.hand,
            "graveyard" => &player.graveyard,
            "exile" => &player.exile,
            "commandZone" => &player.command_zone,
            _ => return Err(EngineError::new("unsupported card movement source zone")),
        };
        let id = cards
            .get(card_index)
            .ok_or_else(|| EngineError::new("missing movement source slot"))?
            .instance_id
            .clone();
        let constraint = (zone.to_owned(), player_index);
        let source = self
            .prepare_card_movement_source(&id, Some(&constraint))?
            .ok_or_else(|| EngineError::new("missing selected card movement source"))?;
        self.take_prepared_movement_card(source)
    }

    /// Search every physical live zone before applying a source restriction.
    /// Duplicate IDs and missing admission cannot be hidden by first-match lookup.
    pub(super) fn prepare_card_movement_source(
        &self,
        id: &str,
        constraint: Option<&(String, usize)>,
    ) -> Result<Option<CardMovementSource>, EngineError> {
        let mut found = None;
        for (index, player) in self.state.players.iter().enumerate() {
            for (zone, cards) in [
                (
                    Some(ObjectZone::Library(player.id.clone())),
                    &player.library,
                ),
                (Some(ObjectZone::Hand(player.id.clone())), &player.hand),
                (
                    Some(ObjectZone::Graveyard(player.id.clone())),
                    &player.graveyard,
                ),
                (Some(ObjectZone::Battlefield), &player.battlefield),
                (Some(ObjectZone::Exile), &player.exile),
                (Some(ObjectZone::Command), &player.command_zone),
                (
                    Some(ObjectZone::OutsideGame(player.id.clone())),
                    &player.sideboard,
                ),
            ] {
                for card in cards.iter().filter(|card| card.instance_id == id) {
                    if found.is_some() {
                        return Err(EngineError::new("ambiguous physical card movement source"));
                    }
                    found = Some((index, zone.clone(), card));
                }
            }
        }
        let Some((index, zone, card)) = found else {
            return Ok(None);
        };
        if constraint.is_some_and(|(name, player)| {
            *player != index || zone.as_ref().is_none_or(|zone| zone.name() != name)
        }) {
            return Ok(None);
        }
        let zone = zone.ok_or_else(|| EngineError::new("unknown card movement source zone"))?;
        if !self
            .state
            .players
            .iter()
            .any(|player| player.id == card.owner)
            || zone.owner().is_some_and(|owner| owner != card.owner)
        {
            return Err(EngineError::new("invalid card movement zone ownership"));
        }
        let identity = if matches!(zone, ObjectZone::OutsideGame(_)) {
            outside_game_movement_identity(card)?
        } else {
            object_identity_of(card)?
        };
        Ok(Some(CardMovementSource {
            zone,
            storage_player_id: self.state.players[index].id.clone(),
            identity,
        }))
    }

    /// Extraction is not itself a zone transition. Keep the old identity until
    /// the actual destination and replacement have been selected.
    pub(super) fn take_prepared_movement_card(
        &mut self,
        source: CardMovementSource,
    ) -> Result<OwnedMovementCard, EngineError> {
        let current = self
            .prepare_card_movement_source(&source.identity.instance_id, None)?
            .ok_or_else(|| EngineError::new("prepared card movement source disappeared"))?;
        if current.identity != source.identity
            || current.zone != source.zone
            || current.storage_player_id != source.storage_player_id
        {
            return Err(EngineError::new("prepared card movement source changed"));
        }
        let player = self.player_index(&source.storage_player_id)?;
        let cards = match &source.zone {
            ObjectZone::Library(_) => &mut self.state.players[player].library,
            ObjectZone::Hand(_) => &mut self.state.players[player].hand,
            ObjectZone::Graveyard(_) => &mut self.state.players[player].graveyard,
            ObjectZone::Exile => &mut self.state.players[player].exile,
            ObjectZone::Command => &mut self.state.players[player].command_zone,
            ObjectZone::OutsideGame(_) => &mut self.state.players[player].sideboard,
            ObjectZone::Battlefield | ObjectZone::Stack => {
                return Err(EngineError::new(
                    "card extraction requires its zone-specific lifecycle",
                ));
            }
        };
        let index = cards
            .iter()
            .position(|card| card.instance_id == source.identity.instance_id)
            .ok_or_else(|| EngineError::new("prepared movement carrier disappeared"))?;
        Ok(OwnedMovementCard {
            source,
            card: cards.remove(index),
        })
    }

    /// There is no clock reservation in OwnedMovementCard. Prepare and install
    /// synchronously at the real transition, after costs/replacements/callbacks.
    pub(super) fn commit_movement_identity(
        &mut self,
        moved: &mut OwnedMovementCard,
        destination: &ObjectZone,
        reason: ObjectTransitionReason,
    ) -> Result<(), EngineError> {
        self.commit_card_zone_transition(&mut moved.card, &moved.source, destination, reason)
    }

    pub(super) fn commit_card_zone_transition(
        &mut self,
        card: &mut CardInstance,
        source: &CardMovementSource,
        destination: &ObjectZone,
        reason: ObjectTransitionReason,
    ) -> Result<(), EngineError> {
        if matches!(source.zone, ObjectZone::OutsideGame(_)) {
            self.admit_card_entering_the_game(card, source, destination, reason)?;
            self.record_card_entered_exile(card, source, destination);
            return Ok(());
        }
        if object_identity_of(card)? != source.identity {
            return Err(EngineError::new(
                "movement carrier lost its authenticated source identity",
            ));
        }
        if destination.owner().is_some_and(|owner| owner != card.owner)
            || !self
                .state
                .players
                .iter()
                .any(|player| player.id == card.owner)
        {
            return Err(EngineError::new(
                "invalid card movement destination ownership",
            ));
        }
        let creates_object = match reason {
            ObjectTransitionReason::Move => source.zone != *destination,
            ObjectTransitionReason::Reorder => {
                if source.zone != *destination || !matches!(destination, ObjectZone::Library(_)) {
                    return Err(EngineError::new(
                        "reordering requires the same owner's library",
                    ));
                }
                false
            }
            ObjectTransitionReason::Reexile => {
                if !matches!(destination, ObjectZone::Exile) {
                    return Err(EngineError::new("re-exile requires the exile destination"));
                }
                true
            }
            ObjectTransitionReason::CommandNewObject => {
                if !matches!(destination, ObjectZone::Command) {
                    return Err(EngineError::new(
                        "command new-object instruction requires command",
                    ));
                }
                true
            }
        };
        if creates_object {
            // CR 400.7: the new object keeps no permission confined to the
            // zone it left (an impulse "you may play that card", an
            // Adventure's exile).
            self.end_card_permissions_confined_to(&card.instance_id, source.zone.name());
            let prepared = prepare_object_identities(
                self.state.battlefield_incarnation_sequence,
                &[&*card],
                IdentityAssignment::NewIncarnation,
            )?;
            install_object_identities(
                &mut self.state.battlefield_incarnation_sequence,
                &mut [card],
                prepared,
            )?;
            if matches!(destination, ObjectZone::Battlefield) {
                self.end_combat_records(&card.instance_id);
            }
        }
        self.record_card_entered_exile(card, source, destination);
        Ok(())
    }

    /// CR 406.1: one record per card put into exile from another zone, read
    /// by `if one or more cards were put into exile this turn`. A token or a
    /// copy of a spell is not a card (CR 111.7, 707.10a). The record keeps no
    /// characteristic: the card may be exiled face down (CR 406.3).
    fn record_card_entered_exile(
        &mut self,
        card: &CardInstance,
        source: &CardMovementSource,
        destination: &ObjectZone,
    ) {
        if !matches!(destination, ObjectZone::Exile)
            || matches!(source.zone, ObjectZone::Exile)
            || card.definition.is_token
            || super::is_spell_copy(card)
        {
            return;
        }
        self.record_event(
            CARD_ENTERED_EXILE,
            Some(card.owner.clone()),
            Some(card.instance_id.clone()),
            serde_json::json!({ "from": source.zone.name() }),
        );
    }
}

impl GameEngine {
    /// CR 400.11 and 400.7: a card brought into the game from outside it
    /// becomes a new object in its destination zone. It had no incarnation
    /// outside the game, so it is admitted rather than re-incarnated. A card
    /// cast from outside the game enters on the stack (CR 601.2a).
    fn admit_card_entering_the_game(
        &mut self,
        card: &mut CardInstance,
        source: &CardMovementSource,
        destination: &ObjectZone,
        reason: ObjectTransitionReason,
    ) -> Result<(), EngineError> {
        if outside_game_movement_identity(card)? != source.identity {
            return Err(EngineError::new(
                "outside-game carrier lost its authenticated source identity",
            ));
        }
        if !matches!(reason, ObjectTransitionReason::Move)
            || matches!(destination, ObjectZone::OutsideGame(_))
            || destination.owner().is_some_and(|owner| owner != card.owner)
            || source.zone.owner() != Some(card.owner.as_str())
        {
            return Err(EngineError::new(
                "invalid destination for a card entering the game",
            ));
        }
        self.admit_new_card_carrier(card)
    }
}

/// A card outside the game is authenticated by its carrier ID and owner only;
/// it must not already carry an incarnation (CR 400.11).
fn outside_game_movement_identity(card: &CardInstance) -> Result<ObjectIdentity, EngineError> {
    if existing_object_identity_of(card)?.is_some() {
        return Err(EngineError::new(
            "a card outside the game cannot carry a game-object incarnation",
        ));
    }
    Ok(ObjectIdentity {
        instance_id: card.instance_id.clone(),
        zone_identity: format!("outsideGame:{}:{}", card.owner, card.instance_id),
    })
}

/// Reset card characteristics while retaining the authenticated old incarnation
/// until a real destination commit installs the new one. Never admits a card.
pub(super) fn reset_owned_movement_card(moved: &mut OwnedMovementCard) -> Result<(), EngineError> {
    reset_movement_card(&mut moved.card, &moved.source)
}

pub(super) fn reset_movement_card(
    card: &mut CardInstance,
    source: &CardMovementSource,
) -> Result<(), EngineError> {
    if matches!(source.zone, ObjectZone::OutsideGame(_)) {
        // Nothing to reset: the card was never a game object, and its
        // admission belongs to the destination commit.
        return if outside_game_movement_identity(card)? == source.identity {
            Ok(())
        } else {
            Err(EngineError::new(
                "outside-game carrier lost its authenticated source identity",
            ))
        };
    }
    if object_identity_of(card)? != source.identity {
        return Err(EngineError::new(
            "departure reset requires the authenticated old incarnation",
        ));
    }
    super::reset_after_leaving_battlefield(card);
    // Perpetual changes (Alchemy) belong to the card, not to the object
    // that left: they are rendered again after the reset.
    super::perpetual_modifications::retain_after_zone_change(card)?;
    GameEngine::assign_tracked_zone_identity(card, &source.identity.zone_identity);
    Ok(())
}

/// Destination replacement is selected once, before identity installation.
/// A one-shot replacement is authenticated by its exact unique value at commit,
/// not by a vector position that cleanup or another move could shift.
pub(super) enum PreparedGraveyardDestination {
    Graveyard {
        source_card_id: String,
    },
    Exile {
        source_card_id: String,
        one_shot_modifier: Option<serde_json::Value>,
        detail: serde_json::Value,
    },
    /// A static or effect-created replacement whose destination is any
    /// zone (`replacement_pipeline.rs`), with its reflexive ability.
    Replaced {
        source_card_id: String,
        zone: super::replacement_pipeline::ReplacedGraveyardZone,
        detail: serde_json::Value,
        reflexive: Option<(CardInstance, serde_json::Value)>,
        /// The source a replacement exile is linked to (CR 607.2a).
        link_source: Option<CardInstance>,
        /// Counters the replacement exile puts on the card (CR 122.6).
        exile_counters: Vec<(String, i32)>,
    },
}

impl PreparedGraveyardDestination {
    pub(super) fn source_card_id(&self) -> &str {
        match self {
            Self::Graveyard { source_card_id }
            | Self::Exile { source_card_id, .. }
            | Self::Replaced { source_card_id, .. } => source_card_id,
        }
    }

    /// The zone the card actually enters under this plan.
    pub(super) fn actual_zone(&self, owner: &str) -> ObjectZone {
        match self {
            Self::Graveyard { .. } => ObjectZone::Graveyard(owner.to_string()),
            Self::Exile { .. } => ObjectZone::Exile,
            Self::Replaced { zone, .. } => zone.object_zone(owner),
        }
    }

    /// The departure destination name of this plan.
    pub(super) fn destination(&self) -> &'static str {
        match self {
            Self::Graveyard { .. } => "graveyard",
            Self::Exile { .. } => "exile",
            Self::Replaced { zone, .. } => zone.destination(),
        }
    }
}

impl GameEngine {
    #[cfg(test)]
    pub(super) fn prepare_graveyard_destination(
        &self,
        player_index: usize,
        card: &CardInstance,
    ) -> Result<PreparedGraveyardDestination, EngineError> {
        self.prepare_graveyard_destination_with(player_index, card, None)
    }

    /// `prepare_graveyard_destination` with the chooser of a CR 616.1 order
    /// between graveyard-destination replacements with different outcomes.
    pub(super) fn prepare_graveyard_destination_with(
        &self,
        player_index: usize,
        card: &CardInstance,
        provider: Option<&mut dyn super::DecisionProvider>,
    ) -> Result<PreparedGraveyardDestination, EngineError> {
        self.prepare_graveyard_destination_among(player_index, card, Vec::new(), provider)
    }

    /// `prepare_graveyard_destination_with` where the moving event adds its
    /// own replacements (`event_proposals`, such as a discard's madness
    /// exile) ahead of the general ones; the owner orders them all.
    pub(super) fn prepare_graveyard_destination_among(
        &self,
        player_index: usize,
        card: &CardInstance,
        event_proposals: Vec<
            super::replacement_pipeline::ReplacementProposal<
                super::replacement_pipeline::GraveyardReplacement,
            >,
        >,
        provider: Option<&mut dyn super::DecisionProvider>,
    ) -> Result<PreparedGraveyardDestination, EngineError> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        use super::replacement_pipeline::{GraveyardReplacementOrigin, ReplacedGraveyardZone};
        use super::*;
        // The finality counter is one of the proposed graveyard-destination
        // replacements (replacement_pipeline.rs). Proposals with one outcome
        // apply in precedence order; different outcomes are chosen by the
        // card's owner (CR 616.1).
        let graveyard_owner_id = self.state.players[player_index].id.clone();
        let mut proposals = event_proposals;
        proposals.extend(self.propose_graveyard_destination_replacements(
            card,
            &graveyard_owner_id,
            &self.shared_battlefield_static_modifiers(),
        ));
        let selected = self.select_graveyard_destination_proposal(card, &proposals, provider)?;
        Ok(match selected {
            Some(proposal) => match proposal.program.origin {
                GraveyardReplacementOrigin::LinkedKeyword { keyword } => {
                    PreparedGraveyardDestination::Exile {
                        source_card_id: card.instance_id.clone(),
                        one_shot_modifier: None,
                        detail: json!({"destination": "exile", "replacement": keyword}),
                    }
                }
                GraveyardReplacementOrigin::SpecificCard { modifier } => {
                    PreparedGraveyardDestination::Exile {
                        source_card_id: card.instance_id.clone(),
                        detail: json!({"destination":"exile", "replacementSourceId":modifier["sourceCardInstanceId"]}),
                        one_shot_modifier: Some(modifier),
                    }
                }
                GraveyardReplacementOrigin::Static | GraveyardReplacementOrigin::Temporary
                    if proposal.program.zone == ReplacedGraveyardZone::Exile
                        && proposal.program.reflexive.is_none()
                        && proposal.program.link_source.is_none()
                        && proposal.program.exile_counters.is_empty() =>
                {
                    PreparedGraveyardDestination::Exile {
                        source_card_id: card.instance_id.clone(),
                        one_shot_modifier: None,
                        detail: json!({
                            "destination": "exile",
                            "replacementSourceId": proposal.source_id,
                            "replacementControllerId": proposal.program.controller.unwrap_or_default(),
                        }),
                    }
                }
                GraveyardReplacementOrigin::Static | GraveyardReplacementOrigin::Temporary => {
                    PreparedGraveyardDestination::Replaced {
                        source_card_id: card.instance_id.clone(),
                        zone: proposal.program.zone,
                        detail: super::replacement_pipeline::graveyard_replacement_detail(
                            &proposal.source_id,
                            proposal.program.controller.as_deref(),
                            proposal.program.zone,
                        ),
                        reflexive: proposal.program.reflexive,
                        link_source: proposal.program.link_source,
                        exile_counters: proposal.program.exile_counters,
                    }
                }
            },
            None => PreparedGraveyardDestination::Graveyard {
                source_card_id: card.instance_id.clone(),
            },
        })
    }

    pub(super) fn validate_prepared_graveyard_destination(
        &self,
        plan: &PreparedGraveyardDestination,
    ) -> Result<Option<usize>, EngineError> {
        let PreparedGraveyardDestination::Exile {
            one_shot_modifier: Some(expected),
            ..
        } = plan
        else {
            return Ok(None);
        };
        let mut matches = self
            .state
            .rule_modifiers
            .iter()
            .enumerate()
            .filter(|(_, current)| *current == expected)
            .map(|(index, _)| index);
        let first = matches.next().ok_or_else(|| {
            EngineError::new("prepared graveyard replacement is no longer available")
        })?;
        if matches.next().is_some() {
            return Err(EngineError::new(
                "prepared graveyard replacement is ambiguous",
            ));
        }
        Ok(Some(first))
    }

    pub(super) fn commit_graveyard_destination(
        &mut self,
        player_index: usize,
        card: CardInstance,
        destination: PreparedGraveyardDestination,
    ) -> Result<bool, EngineError> {
        if player_index >= self.state.players.len() {
            return Err(EngineError::new(
                "invalid prepared graveyard destination player",
            ));
        }
        if destination.source_card_id() != card.instance_id {
            return Err(EngineError::new(
                "prepared graveyard policy belongs to a different source card",
            ));
        }
        let consume = self.validate_prepared_graveyard_destination(&destination)?;
        match destination {
            PreparedGraveyardDestination::Graveyard { .. } => {
                self.state.players[player_index].graveyard.push(card);
                Ok(true)
            }
            PreparedGraveyardDestination::Exile { detail, .. } => {
                if let Some(index) = consume {
                    self.state.rule_modifiers.remove(index);
                }
                let card_id = card.instance_id.clone();
                let owner = self.state.players[player_index].id.clone();
                self.state.players[player_index].exile.push(card);
                self.record_event(
                    "graveyardDestinationReplaced",
                    Some(owner),
                    Some(card_id),
                    detail,
                );
                Ok(false)
            }
            PreparedGraveyardDestination::Replaced {
                zone,
                detail,
                reflexive,
                link_source,
                exile_counters,
                ..
            } => {
                let mut card = card;
                // CR 122.6: the card enters exile with the counters.
                if zone == super::replacement_pipeline::ReplacedGraveyardZone::Exile {
                    for (counter, count) in exile_counters {
                        *card.counters.entry(counter).or_insert(0) += count;
                    }
                }
                let card_id = card.instance_id.clone();
                let owner = self.state.players[player_index].id.clone();
                self.place_replaced_graveyard_card(player_index, card, zone);
                if let Some(source) = link_source
                    && zone == super::replacement_pipeline::ReplacedGraveyardZone::Exile
                {
                    self.register_linked_exiled_card(&source, &card_id)?;
                }
                self.record_event(
                    "graveyardDestinationReplaced",
                    Some(owner),
                    Some(card_id),
                    detail,
                );
                self.publish_graveyard_replacement_reflexive(reflexive);
                Ok(false)
            }
        }
    }
}
