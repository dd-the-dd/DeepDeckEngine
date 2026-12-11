//! Player antecedents an effect program's earlier actions publish for the
//! performer of a later clause (CR 608.2c). The program parent hands the
//! actions read so far; nothing here reads tokens. A plural player anaphor
//! (`those players`, `they each`) names the one player set the immediately
//! preceding action named, and a relative of a later population (`each
//! player who does`) observes the per-player performance of the
//! immediately preceding population action. Nothing is guessed: without a
//! producer the reader's diagnostic stands.
use super::{
    DamageRecipientNode, LocalEffectNode, PerformerNode, PlayerBinding, PlayerSetReferenceNode,
    QuantifiedPlayerActionNode,
};

/// The plural player set the immediately preceding action named, as the
/// performer a later `those players` / `they each` names (CR 608.2c): the
/// population a damage action was dealt to (`deals 2 damage to each
/// opponent`), the population of a quantified player action (`each player
/// discards a card`), or the population or declared players of a performed
/// action (`each opponent sacrifices ...`, `two target players each ...`).
/// A restricted population (`each player who ...`) is not re-read after
/// the action changed the game: it publishes no set. A singular player is
/// `that player`'s antecedent, never a plural one.
pub(in crate::oracle::canonical) fn prior_player_set_performer(
    effects: &[LocalEffectNode],
) -> Option<PerformerNode> {
    let effect_index = effects.len().checked_sub(1)?;
    match effects.last()? {
        LocalEffectNode::DealDamage(damage) => damage_player_set(&damage.recipient),
        LocalEffectNode::Choose(choice) => declared_player_set(choice, effect_index),
        LocalEffectNode::QuantifiedPlayerAction(QuantifiedPlayerActionNode {
            players,
            excluding_controller,
            ..
        }) => Some(PerformerNode::Population {
            players: *players,
            excluding_controller: *excluding_controller,
        }),
        LocalEffectNode::Performed(node) => match &node.performer {
            PerformerNode::Population {
                players,
                excluding_controller,
            } => Some(PerformerNode::Population {
                players: *players,
                excluding_controller: *excluding_controller,
            }),
            PerformerNode::DeclaredPlayers { binding, .. }
            | PerformerNode::BoundPlayers(binding) => Some(PerformerNode::BoundPlayers(*binding)),
            _ => None,
        },
        _ => None,
    }
}

/// `Choose two target players.`, `Choose any number of target opponents.`
/// (CR 115.1, 601.2c): one declaration of several target players, as the
/// set its declared members form. The slot is declared under the choose
/// instruction's own key; a later `each of them` performs its clause once
/// per declared player (`BoundPlayers` of that key). A single player slot is
/// `that player`'s antecedent, and a slot that may also hold a permanent
/// (`target players or planeswalkers`) is no player set.
fn declared_player_set(
    choice: &super::ChooseInstructionNode,
    effect_index: usize,
) -> Option<PerformerNode> {
    let super::ChoiceDomainNode::DeclaredTargets(targets) = &choice.domain else {
        return None;
    };
    let [slot] = targets.slots.as_slice() else {
        return None;
    };
    (matches!(slot.selector, super::TargetSelector::Player(_))
        && !slot.exclude_source
        && (slot.count.is_some() || slot.cardinality.maximum > 1))
        .then_some(PerformerNode::BoundPlayers(PlayerBinding(effect_index)))
}

/// The one player population a damage recipient names, alone or as the
/// only player group of a coordinated recipient (`each creature and each
/// player`).
fn damage_player_set(recipient: &DamageRecipientNode) -> Option<PerformerNode> {
    let population = |players: PlayerSetReferenceNode| PerformerNode::Population {
        players,
        excluding_controller: false,
    };
    match recipient {
        DamageRecipientNode::PlayerSet(players) => Some(population(*players)),
        DamageRecipientNode::All(groups) => {
            let mut sets = groups.iter().filter_map(|group| match group {
                DamageRecipientNode::PlayerSet(players) => Some(*players),
                _ => None,
            });
            let players = sets.next()?;
            sets.next().is_none().then(|| population(players))
        }
        _ => None,
    }
}

/// The immediately preceding population action whose per-player
/// performance a later relative observes (`Each player may shuffle ...
/// Each player who does draws seven cards`, `Each opponent discards a card.
/// Each opponent who can't loses 3 life.`, CR 608.2c): an action performed
/// by an unrestricted population, or one action of a quantified player
/// subject that each member performs in a player loop (a discard, a draw or
/// a mill). `optional` is true for a permission (`each player may`), where
/// `who doesn't` names the players who declined or could not; a mandatory
/// instruction's `who can't` names the players who could not perform it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PopulationPerformanceProducer {
    pub effect_index: usize,
    pub players: PlayerSetReferenceNode,
    pub excluding_controller: bool,
    pub optional: bool,
    /// The instruction each member was given is a library search (CR
    /// 701.23): a written-out restatement `who searched their library this
    /// way` names the members who performed it. A search records no object
    /// a count could read, so only its performance is observed.
    pub searches_library: bool,
}

/// The population performance producer the immediately preceding action is,
/// when it is one.
pub(in crate::oracle::canonical) fn population_performance_producer(
    effects: &[LocalEffectNode],
) -> Option<PopulationPerformanceProducer> {
    let effect_index = effects.len().checked_sub(1)?;
    let node = match effects.last()? {
        LocalEffectNode::Performed(node) => node,
        LocalEffectNode::QuantifiedPlayerAction(QuantifiedPlayerActionNode {
            players,
            excluding_controller,
            actions,
        }) => {
            return matches!(
                actions.as_slice(),
                [super::QuantifiedPlayerAction::Discard(_)
                    | super::QuantifiedPlayerAction::Draw(_)
                    | super::QuantifiedPlayerAction::Mill(_)]
            )
            .then_some(PopulationPerformanceProducer {
                effect_index,
                players: *players,
                excluding_controller: *excluding_controller,
                optional: false,
                searches_library: false,
            });
        }
        _ => return None,
    };
    let PerformerNode::Population {
        players,
        excluding_controller,
    } = &node.performer
    else {
        return None;
    };
    Some(PopulationPerformanceProducer {
        effect_index,
        players: *players,
        excluding_controller: *excluding_controller,
        optional: matches!(node.effect.as_ref(), LocalEffectNode::OptionalSequence(_)),
        searches_library: instruction_searches_library(node.effect.as_ref()),
    })
}

/// Whether a member's instruction opens with a library search (CR 701.23),
/// alone or as the first action of a permission (`each player may search
/// their library for ... and put ...`). Every later action of the
/// instruction belongs to the same performance (CR 608.2c, 609.3).
fn instruction_searches_library(effect: &LocalEffectNode) -> bool {
    match effect {
        LocalEffectNode::ControllerLibrarySearch(_) | LocalEffectNode::OptionalLibrarySearch(_) => {
            true
        }
        LocalEffectNode::OptionalSequence(sequence) => sequence
            .effects
            .first()
            .is_some_and(instruction_searches_library),
        _ => false,
    }
}

/// True when the producer's record decides the relative for every member of
/// the consumer population (CR 608.2c). A member outside the producer's
/// population was never given its instruction: it did not perform it, so a
/// positive outcome (`each player who does`, `who searched their library
/// this way`) may restate the instruction of a narrower population; a
/// negative one (`who didn't`, `who can't`) needs every member to have been
/// given the instruction.
pub(in crate::oracle::canonical) fn population_observed_by_producer(
    producer: &PopulationPerformanceProducer,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
    performed: bool,
) -> bool {
    performed || population_within_producer(producer, players, excluding_controller)
}

/// True when every member of the consumer population is a member of the
/// producer's population, so each member either performed the producer's
/// instruction or did not (CR 101.4): every player contains any
/// population; the opponents contain the opponents only.
pub(in crate::oracle::canonical) fn population_within_producer(
    producer: &PopulationPerformanceProducer,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
) -> bool {
    let opponents = |players: PlayerSetReferenceNode, excluding_controller: bool| {
        players == PlayerSetReferenceNode::OpponentsOfAbilityController && !excluding_controller
    };
    (producer.players == PlayerSetReferenceNode::EachPlayer && !producer.excluding_controller)
        || (opponents(producer.players, producer.excluding_controller)
            && opponents(players, excluding_controller))
}

/// The offset of a player binding a sequence inherits from the scope that
/// encloses it (CR 608.2c): an `If you do` body after its producing
/// instruction, or a `you may` sentence read inside a sequence. Such a scope
/// is read as its own sequence, whose effect indices restart at zero, so the
/// enclosing scope's player binding at index `i` is written `BASE + i`. The
/// lowering seeds the same keys with the target ids the enclosing scope
/// declared (`performer_lowering::inherited_player_target_ids`); the binding
/// is never a declaration of the inheriting sequence.
pub(in crate::oracle::canonical) const INHERITED_PLAYER_BINDING_BASE: usize = 1 << 20;

/// The binding an inheriting sequence names the enclosing scope's player
/// binding `enclosing` with.
pub(in crate::oracle::canonical) fn inherited_player_binding(enclosing: usize) -> PlayerBinding {
    PlayerBinding(INHERITED_PLAYER_BINDING_BASE.saturating_add(enclosing))
}

/// True when `index` is a player binding inherited from an enclosing scope,
/// not one the sequence's own actions declared. `usize::MAX` is the
/// declaration placeholder of a reader without a declaration slot.
pub(in crate::oracle::canonical) fn is_inherited_player_binding(index: usize) -> bool {
    (INHERITED_PLAYER_BINDING_BASE..usize::MAX).contains(&index)
}

/// The effect index of the latest player declaration of a sequence (CR
/// 115.1, 601.2c): a declared target player that performs an action or
/// whose zone, life or library an action reads, or a chosen player target.
/// It is the player a later scope's `that player` / `they` names when the
/// sequence is that scope's producer. Inherited bindings are not
/// re-published: only the sequence's own declarations are.
pub(in crate::oracle::canonical) fn sequence_player_declaration(
    effects: &[LocalEffectNode],
) -> Option<usize> {
    effects
        .iter()
        .enumerate()
        .rev()
        .find_map(|(effect_index, effect)| {
            let declared = match effect {
                LocalEffectNode::Choose(super::ChooseInstructionNode {
                    domain:
                        super::ChoiceDomainNode::PlayerTarget(_) | super::ChoiceDomainNode::Player(_),
                    ..
                }) => Some(effect_index),
                LocalEffectNode::TargetPlayerLife(life) if life.declares_target => {
                    Some(life.player.effect_index)
                }
                LocalEffectNode::PlayerAction(super::PlayerActionNode {
                    player: super::PlayerEffectSubject::DeclaredTarget { binding, .. },
                    ..
                }) => Some(binding.0),
                LocalEffectNode::Performed(node) => {
                    node.performer.declared_player().map(|binding| binding.0)
                }
                LocalEffectNode::ControllerLibrarySearch(search)
                    if matches!(
                        search.origin.holder,
                        super::SearchedPlayer::DeclaredTarget(_)
                    ) =>
                {
                    Some(effect_index)
                }
                LocalEffectNode::CardAction(action)
                    if super::card_action_declares_zone_owner(action) =>
                {
                    Some(effect_index)
                }
                _ => None,
            };
            declared.filter(|index| !is_inherited_player_binding(*index))
        })
}

/// The context of a scope that follows `producer` and reads its player
/// antecedent (`... You may choose a nonland card from it. If you do, that
/// player discards that card.`, CR 608.2c): `that player` and `they` in the
/// scope name the producer's latest declared player. Without a declaration
/// the context is unchanged and the reader's own diagnostic stands.
pub(in crate::oracle::canonical) fn inherit_producer_player_antecedent(
    context: &super::EffectRecognitionContext,
    producer: &super::EffectSequenceNode,
) -> super::EffectRecognitionContext {
    let mut inherited = context.clone();
    if let Some(index) = sequence_player_declaration(&producer.effects) {
        inherited.inherited_player_target = Some(inherited_player_binding(index));
    }
    inherited
}

#[cfg(test)]
#[path = "player_antecedent_tests.rs"]
mod tests;
