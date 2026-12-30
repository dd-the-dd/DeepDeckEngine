//! The performer of a clause (CR 608.2c, 109.5): the player its subject
//! names. The clause reads the subject and checks the verb's agreement; the
//! ordinary action readers then read the predicate as the performer's own
//! instruction, in the second person (`that player creates a token` is the
//! instruction `create a token` performed by that player). The lowering puts
//! the performer on every primitive of the action; the engine runs them as
//! that player's.
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::player_subject::{
    PlayerAnaphor, player_anaphor_at, recognize_defending_player_subject,
    recognize_object_related_player_subject, recognize_player_effect_subject,
    recognize_restricted_player_effect_subject,
};
use super::{
    ObjectPlayerRelation, ObjectSubjectAntecedent, PlayerBinding, PlayerEffectSubject,
    PlayerSetReferenceNode, VerbAgreement, clause_verb_unsupported, defending_player_starts,
    lookup_verb, object_related_player_head_length,
};
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::recognize_entities;

/// Who performs an action other than the ability's controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PerformerNode {
    /// One player the binding environment names.
    Player(PlayerEffectSubject),
    /// `each player|opponent|other player`: every player of the population
    /// performs the action in turn order (CR 101.4).
    Population {
        players: PlayerSetReferenceNode,
        excluding_controller: bool,
    },
    /// `each player who controls the most lands`, `each opponent who
    /// doesn't control an Elf`, `each player other than its controller`:
    /// every member of the restricted population performs the action in turn
    /// order (CR 101.4, 102.1-102.3). The members are the population's
    /// players satisfying the relative predicate when the action begins.
    FilteredPopulation(Box<super::PlayerPopulationQueryNode>),
    /// `the player to your left|right` (CR 101.4, 800.4j): the nearest
    /// player still in the game in that direction of the seating order.
    SeatNeighbor(SeatDirection),
    /// `an opponent`: one player of the population, chosen by the ability's
    /// controller on resolution (CR 608.2d). `binding` names the choice: every
    /// later verb the same subject continues reads the same chosen player.
    Chosen {
        players: PlayerSetReferenceNode,
        binding: PlayerBinding,
    },
    /// `two|up to N|any number of target players|opponents each VERB`: the
    /// players one target decision declares under `binding` (CR 115.1,
    /// 601.2c); each of them performs the action in turn order.
    DeclaredPlayers {
        target: super::TargetListNode,
        binding: PlayerBinding,
    },
    /// The same declared players, already declared by an earlier verb of
    /// the clause (`each lose 2 life and sacrifice a creature`).
    BoundPlayers(PlayerBinding),
    /// `For each OBJECT VERBed this way, its controller|owner ACTION`: the
    /// action is performed once per object the earlier action at
    /// `effect_index` affected, each time by that object's player, read by
    /// its last known information once it left the battlefield (CR 608.2c,
    /// 608.2h, 108.3, 109.4).
    EachAffectedObject {
        relation: ObjectPlayerRelation,
        effect_index: usize,
        filter: super::ActionResultFilter,
    },
    /// `the exiled card's owner` outside an exile of this program: the owner
    /// of the card a linked exile of the source exiled (CR 607.2a, 108.3),
    /// read when the action resolves. Card composition pairs the reader with
    /// exactly one exiling ability of the face, as for every other reader of
    /// `the exiled card`.
    LinkedExileOwner,
    /// `that source's controller` in a damage event (CR 120.1, 603.2): the
    /// player who controlled the source of the triggering damage when it
    /// dealt that damage, which the event's record keeps (its last known
    /// information once the source left its zone, CR 608.2h).
    DamageSourceController,
    /// `the active player`, `the player whose turn it is`, `the attacking
    /// player`: the one player whose turn it is when the action resolves
    /// (CR 102.1); the attacking player is the active player (CR 506.2).
    TurnPlayer,
    /// `enchanted player` (CR 303.4): the player the source Aura is attached
    /// to, or was as it last existed on the battlefield (CR 113.7a).
    EnchantedPlayer,
}

/// A direction of the seating order (CR 101.4: turn order passes to the
/// left).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SeatDirection {
    Left,
    Right,
}

impl PerformerNode {
    /// The performer a subjectless later verb of the same sentence continues
    /// (`target opponent reveals their hand and discards a card`): a declared
    /// target is declared once, then bound; every other performer is itself.
    pub(in crate::oracle::canonical) fn continued(&self) -> Self {
        match self {
            Self::Player(PlayerEffectSubject::DeclaredTarget { binding, .. }) => {
                Self::Player(PlayerEffectSubject::Bound(*binding))
            }
            Self::DeclaredPlayers { binding, .. } => Self::BoundPlayers(*binding),
            other => other.clone(),
        }
    }

    /// Whether exactly one player performs the action, so that a later
    /// `they` of the same sentence (`... unless they pay {1}`) names that
    /// player. Populations and declared player lists are several players.
    pub(in crate::oracle::canonical) fn single_player(&self) -> bool {
        matches!(
            self,
            Self::Player(_)
                | Self::SeatNeighbor(_)
                | Self::Chosen { .. }
                | Self::LinkedExileOwner
                | Self::DamageSourceController
                | Self::TurnPlayer
                | Self::EnchantedPlayer
        )
    }

    /// The player binding a later `that player` names after this performer:
    /// only a declared target is a program-level player antecedent.
    pub(in crate::oracle::canonical) fn declared_player(&self) -> Option<PlayerBinding> {
        match self {
            Self::Player(PlayerEffectSubject::DeclaredTarget { binding, .. }) => Some(*binding),
            _ => None,
        }
    }
}

/// `[each player] puts all cards they exiled this way onto the battlefield`
/// after an earlier `each player exiles CARDS from their ZONE` of the same
/// population (CR 608.2c). A player's zone holds only cards that player owns
/// (CR 400.3), so the cards each player exiled are the exiled cards they own:
/// the players' moves are one simultaneous move (CR 101.4) of every card
/// exiled this way, each under its owner's control (CR 110.2a). Returns that
/// move and the position after it; `None` when the clause or its producer has
/// another shape. `cursor` is at the performer's verb.
pub(in crate::oracle::canonical) fn population_own_exiles_move(
    cursor: &OracleTokenCursor<'_>,
    performer: &PerformerNode,
    earlier: &[super::LocalEffectNode],
) -> Option<(super::CardActionNode, usize)> {
    if !matches!(performer, PerformerNode::Population { .. })
        || !earlier.iter().any(|effect| {
            matches!(effect, super::LocalEffectNode::Performed(producer)
                if producer.performer == *performer && exiles_own_cards(&producer.effect))
        })
    {
        return None;
    }
    let mut trial = cursor.clone();
    let verb = trial
        .peek()
        .filter(|raw| {
            ["put", "puts", "return", "returns"]
                .iter()
                .any(|form| raw.eq_ignore_ascii_case(form))
        })?
        .to_owned();
    trial.consume(&verb).ok()?;
    trial
        .consume_phrase(&["all", "cards", "they", "exiled", "this", "way"])
        .ok()?;
    let super::CardMoveDestinationAttempt::Recognized(destination) =
        super::try_recognize_card_move_destination(&mut trial)
    else {
        return None;
    };
    let mut destination = destination.node;
    if destination.zone != super::CardZoneName::Battlefield
        || destination.owner
            != super::CardMoveOwnerNode::Player(super::LocalPlayerReference::Controller)
        || !destination.alternatives.is_empty()
        || destination.attacking.is_some()
        || destination.attached_to.is_some()
    {
        return None;
    }
    destination.owner = super::CardMoveOwnerNode::EachCardOwner;
    let cards = super::CardOperandNode::Selection(super::CardSelectionOperandNode {
        quantity: super::CardSelectionQuantityNode::All { except_cast: false },
        predicate: None,
        from: super::CardCollectionReferenceNode::Antecedent,
        via: Some(super::CardCollectionVerb::Exiled),
        random: false,
        slots: None,
    });
    Some((
        super::CardActionNode::Move { cards, destination },
        trial.position(),
    ))
}

/// `exile CARDS from your ZONE`, read in the performer's person.
fn exiles_own_cards(effect: &super::LocalEffectNode) -> bool {
    matches!(
        effect,
        super::LocalEffectNode::CardAction(super::CardActionNode::Move {
            cards: super::CardOperandNode::ZoneCollection(collection),
            destination,
        }) if destination.zone == super::CardZoneName::Exile
            && collection.owner
                == super::CardZoneOwnerNode::Player(super::LocalPlayerReference::Controller)
    )
}

/// The shared clause modality at the cursor after a performer subject
/// (CR 608.2c, 608.2d). Only the indicative and `may` are a performer's
/// instruction; another modal (`can't`, `would`) is no performed action and
/// is refused by the caller with the clause's own diagnostic.
pub(in crate::oracle::canonical) fn performer_modality(
    cursor: &OracleTokenCursor<'_>,
) -> super::ClauseModality {
    match cursor.peek().and_then(super::lookup_auxiliary) {
        Some((super::Auxiliary::May, _)) => super::ClauseModality::May,
        Some((super::Auxiliary::Would, _)) => super::ClauseModality::Would,
        Some((super::Auxiliary::Cannot, _)) => super::ClauseModality::Cannot,
        _ => super::ClauseModality::Indicative,
    }
}

/// `PLAYER may VERB ...` read as the performer's own permission: the
/// predicate after `may` in the performer's person, and the subject's last
/// token read as `you`, so the shared permission reader (`you may ...`)
/// owns the optional sentence. Returns the tokens and the position of that
/// `you`. Spans and indices stay the original ones. `cursor` is at `may`.
pub(in crate::oracle::canonical) fn person_shifted_permission_tokens(
    cursor: &OracleTokenCursor<'_>,
    subject: &str,
) -> MachineResult<(Vec<RecognizedEntity>, usize)> {
    let mut verb = cursor.clone();
    verb.enter("clause.performer.may");
    let may = verb.position();
    verb.require(may > 0, "a performer subject before `may`")?;
    verb.consume("may")?;
    let mut tokens = person_shifted_tokens(&verb, VerbAgreement::Base, subject)?;
    replace_word(&mut tokens[may - 1], "you");
    Ok((tokens, may - 1))
}

/// The position of the period that ends the permission's sentence at the
/// cursor; quoted abilities and reminder parentheses are nested scopes (CR
/// 113.1, 207.2a). A permission owns its sentence only.
pub(in crate::oracle::canonical) fn permission_sentence_end(
    cursor: &OracleTokenCursor<'_>,
) -> MachineResult<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        match raw {
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ if quoted => {}
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "." if depth == 0 => return Ok(cursor.position() + offset),
            _ => {}
        }
        offset += 1;
    }
    Err(cursor.fail("a complete permission sentence"))
}

/// The end of a population's permission (`each player may VERB ...`): its
/// sentence, or the `, then` that hands the sentence to another quantified
/// subject (`each player may draw a card, then each player who drew a card
/// this way gains 1 life`, CR 608.2c). The later subject's instruction is a
/// separate step of the sequence, not part of each member's permission.
pub(in crate::oracle::canonical) fn population_permission_end(
    cursor: &OracleTokenCursor<'_>,
) -> MachineResult<usize> {
    let sentence_end = permission_sentence_end(cursor)?;
    let mut depth = 0usize;
    let mut quoted = false;
    for offset in 0..sentence_end - cursor.position() {
        match cursor.peek_ahead(offset) {
            Some("\"" | "\u{201c}" | "\u{201d}") => quoted = !quoted,
            _ if quoted => {}
            Some("(") => depth += 1,
            Some(")") => depth = depth.saturating_sub(1),
            Some(",")
                if depth == 0
                    && cursor
                        .peek_ahead(offset + 1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("then"))
                    && cursor
                        .peek_ahead(offset + 2)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("each")) =>
            {
                return Ok(cursor.position() + offset);
            }
            _ => {}
        }
    }
    Ok(sentence_end)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PerformedEffectNode {
    pub performer: PerformerNode,
    pub effect: Box<super::LocalEffectNode>,
}

/// The bindings the sequence proved for a performer subject.
#[derive(Clone, Debug, Default)]
pub(in crate::oracle::canonical) struct PerformerContext {
    pub player_antecedent: Option<PlayerBinding>,
    pub event_player: bool,
    pub defending_player: bool,
    /// The triggering event declares an attack (`FrameBindings::attack_event`).
    pub attack_event: bool,
    pub object_antecedent: Option<ObjectSubjectAntecedent>,
    /// The one player an earlier action named only through its singular
    /// object (`return target permanent to its owner's hand`, `target
    /// creature an opponent controls`): the antecedent of `that player` when
    /// no player was declared or bound (CR 108.3, 109.4).
    pub object_player_antecedent: Option<(ObjectPlayerRelation, super::PermanentEffectReference)>,
    /// The plural player set the immediately preceding action named
    /// (`player_antecedent::prior_player_set_performer`): the antecedent of
    /// `those players` / `they each` (CR 608.2c).
    pub player_set_antecedent: Option<PerformerNode>,
    /// The immediately preceding population action whose per-player
    /// performance a relative of this subject observes (`each player who
    /// does`, `player_antecedent::population_performance_producer`).
    pub performance_producer: Option<super::PopulationPerformanceProducer>,
    /// The one player other than the controller who performed the previous
    /// action of the same sentence (`an opponent creates two Treasure
    /// tokens and they scry 2`), as its later verbs continue it
    /// (`PerformerNode::continued`): the antecedent of a singular `they`
    /// no program antecedent names (CR 608.2c). Only the sequence sets it.
    pub sentence_performer: Option<PerformerNode>,
}

/// A performer subject at the cursor and the agreement its verb takes.
/// `None` when no player subject other than the controller starts here; a
/// subject whose binding fails is the clause's failure. Without a
/// declaration slot, `target player` is no performer here.
pub(in crate::oracle::canonical) fn recognize_performer(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
) -> Option<MachineResult<(PerformerNode, VerbAgreement)>> {
    recognize_declaring_performer(cursor, context, None)
}

/// The performer reader of an effect program that can declare a player
/// slot: `target player|opponent` declares one target player under
/// `declaration` (CR 115.1, 601.2c), and `an opponent` is chosen on
/// resolution under the same binding (CR 608.2d). Every other head is the
/// one [`recognize_performer`] reads.
pub(in crate::oracle::canonical) fn recognize_declaring_performer(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
    declaration: Option<PlayerBinding>,
) -> Option<MachineResult<(PerformerNode, VerbAgreement)>> {
    let head = (0..4)
        .map(|offset| cursor.peek_ahead(offset).unwrap_or("").to_ascii_lowercase())
        .collect::<Vec<_>>();
    let is = |offset: usize, word: &str| head[offset] == word;
    cursor.enter("clause.performer");
    if is(0, "each") && (is(1, "player") || is(1, "opponent")) {
        let players = if is(1, "player") {
            PlayerSetReferenceNode::EachPlayer
        } else {
            PlayerSetReferenceNode::OpponentsOfAbilityController
        };
        return Some(
            cursor
                .advance_to(cursor.position() + 2)
                .and_then(|()| restricted_population(cursor, context, players, false)),
        );
    }
    // `each other player` (CR 102.1): every player but the player the
    // triggering event records when the trigger binds one (`Whenever a
    // player casts ..., each other player ...`); otherwise every player but
    // the ability controller. When the event's player is the controller
    // (`Whenever you ...`) both readings name the same players.
    if is(0, "each") && is(1, "other") && is(2, "player") {
        return Some(cursor.advance_to(cursor.position() + 3).and_then(|()| {
            if context.event_player {
                restricted_population(
                    cursor,
                    context,
                    PlayerSetReferenceNode::PlayersOtherThanEventPlayer,
                    false,
                )
            } else {
                restricted_population(cursor, context, PlayerSetReferenceNode::EachPlayer, true)
            }
        }));
    }
    // `each of your opponents`, `each of that player's opponents`: the
    // shared partitive population (`player_set.rs`).
    if super::partitive_player_population_width(cursor).is_some() {
        return Some(
            super::recognize_partitive_player_population(cursor)
                .and_then(|players| restricted_population(cursor, context, players, false)),
        );
    }
    if let Some(direction) = seat_neighbor_at(cursor) {
        cursor.enter("clause.performer.seat-neighbor");
        return Some(cursor.advance_to(cursor.position() + 5).map(|()| {
            (
                PerformerNode::SeatNeighbor(direction),
                VerbAgreement::ThirdPersonSingular,
            )
        }));
    }
    // `those players [each] VERB`, `they each VERB` (CR 608.2c): the plural
    // player set the preceding action named. `they each` is that set only
    // when the preceding action named one; otherwise `they` keeps its
    // singular reading below.
    // `each of them` / `each of those players` (CR 608.2c): the
    // distributive partitive of the same set; `each of them` is a player
    // set only when the preceding action named one, otherwise the object
    // reader keeps the pronoun.
    if let Some((width, agreement)) = plural_player_anaphor_width(&head)
        && (is(0, "those")
            || (is(0, "each") && is(2, "those"))
            || context.player_set_antecedent.is_some())
    {
        return Some(recognize_plural_player_anaphor(
            cursor, context, width, agreement,
        ));
    }
    // `If the player does, they ...` (CR 608.2c): in the body of an outcome
    // whose producing instruction another player performed, the singular
    // player anaphor names that performer
    // (`effect_program::with_prior_step_performer`).
    if let Some(performed) = prior_step_performer_at(cursor, context) {
        return Some(performed);
    }
    if is(0, "they") && (context.player_antecedent.is_some() || context.event_player) {
        let player = context
            .player_antecedent
            .map_or(PlayerEffectSubject::EventPlayer, PlayerEffectSubject::Bound);
        return Some(
            cursor
                .consume("they")
                .map(|()| (PerformerNode::Player(player), VerbAgreement::Base)),
        );
    }
    // The singular `they` of one other player (CR 608.2c): the player the
    // previous action named through its object, else the player `that
    // player` names at this position (`Whenever a creature an opponent
    // controls dies, they may pay 3 life`). Without such a player `they` is
    // no performer here and other readers keep the clause.
    if is(0, "they") && !is(1, "each") {
        if let Some((relation, object)) = context.object_player_antecedent {
            cursor.enter("clause.performer.object-player-they");
            return Some(cursor.consume("they").map(|()| {
                (
                    PerformerNode::Player(PlayerEffectSubject::ObjectRelation { relation, object }),
                    VerbAgreement::Base,
                )
            }));
        }
        let mut trial = cursor.clone();
        if let Ok(performer) = recognize_singular_they(&mut trial, context) {
            *cursor = trial;
            return Some(Ok(performer));
        }
        // `then an opponent creates two Treasure tokens and they scry 2`
        // (CR 608.2c): the one player who performed the previous action of
        // the same sentence, when no program antecedent names another.
        if let Some(performer) = context.sentence_performer.clone() {
            cursor.enter("clause.performer.sentence-performer-they");
            return Some(
                cursor
                    .consume("they")
                    .map(|()| (performer, VerbAgreement::Base)),
            );
        }
    }
    let single = |player: MachineResult<PlayerEffectSubject>| {
        player.map(|player| {
            (
                PerformerNode::Player(player),
                VerbAgreement::ThirdPersonSingular,
            )
        })
    };
    if let Some(declaration) = declaration
        && declared_players_each_starts(cursor)
    {
        return Some(recognize_declared_players(cursor, declaration));
    }
    // `up to one target player|opponent VERBs` (CR 115.1, 601.2c): a
    // declaration of zero or one player. The declared player, if any,
    // performs the clause; with none declared nobody does.
    if let Some(declaration) = declaration
        && optional_declared_player_starts(cursor)
    {
        return Some(recognize_optional_declared_player(cursor, declaration));
    }
    if let Some(declaration) = declaration {
        // `target player|opponent VERBs`: one declared target player. A
        // possessive head (`target player's`) is a zone owner, never here.
        if is(0, "target") && (is(1, "player") || is(1, "opponent")) {
            return Some(single(recognize_restricted_player_effect_subject(
                cursor,
                declaration,
                context.player_antecedent,
                context.event_player,
            )));
        }
        // `a player|an opponent of your choice VERBs` (CR 608.2d): the same
        // resolution choice by the controller, its chooser written.
        if let Some(players) = chosen_player_of_your_choice_at(cursor) {
            cursor.enter("clause.performer.chosen-of-your-choice");
            return Some(cursor.advance_to(cursor.position() + 5).map(|()| {
                (
                    PerformerNode::Chosen {
                        players,
                        binding: declaration,
                    },
                    VerbAgreement::ThirdPersonSingular,
                )
            }));
        }
        // `an opponent VERBs`: the controller chooses one opponent while the
        // effect resolves; no target is declared (CR 608.2d).
        if is(0, "an") && is(1, "opponent") {
            cursor.enter("clause.performer.chosen-opponent");
            return Some(cursor.advance_to(cursor.position() + 2).map(|()| {
                (
                    PerformerNode::Chosen {
                        players: PlayerSetReferenceNode::OpponentsOfAbilityController,
                        binding: declaration,
                    },
                    VerbAgreement::ThirdPersonSingular,
                )
            }));
        }
    }
    // `the active player`, `the player whose turn it is`, `the attacking
    // player` (CR 102.1, 506.2): the turn's player, read on resolution.
    if let Some(width) = turn_player_width(cursor) {
        cursor.enter("clause.performer.turn-player");
        return Some(cursor.advance_to(cursor.position() + width).map(|()| {
            (
                PerformerNode::TurnPlayer,
                VerbAgreement::ThirdPersonSingular,
            )
        }));
    }
    // `enchanted player VERBs` (CR 303.4): the player the source Aura is
    // attached to. Only an Aura source names it.
    if is(0, "enchanted")
        && is(1, "player")
        && super::installed_binding_environment(cursor).source_attachment
            == Some(super::AttachedObjectRole::Enchanted)
    {
        cursor.enter("clause.performer.enchanted-player");
        return Some(cursor.advance_to(cursor.position() + 2).map(|()| {
            (
                PerformerNode::EnchantedPlayer,
                VerbAgreement::ThirdPersonSingular,
            )
        }));
    }
    // `the player with the most life gains control of ...`: the one player a
    // superlative singles out (none on a tie), CR 102.1.
    if super::definite_player_description_starts(cursor) {
        cursor.enter("clause.performer.definite-description");
        let relative = super::PlayerRelativeContext {
            player_antecedent: context.player_antecedent,
            event_player: context.event_player,
            object_antecedent: context.object_antecedent.clone(),
            performance_producer: context.performance_producer,
        };
        return Some(
            super::recognize_definite_player_description(cursor, &relative).map(|query| {
                (
                    PerformerNode::FilteredPopulation(Box::new(query)),
                    VerbAgreement::ThirdPersonSingular,
                )
            }),
        );
    }
    // `that attacking player` (CR 506.2, 508.1): the player who declared
    // the triggering attack is the active player, read on resolution like
    // `the attacking player`. Only an attack event names it.
    if player_anaphor_at(cursor) == Some(PlayerAnaphor::ThatAttackingPlayer) {
        cursor.enter("clause.performer.attacking-player");
        if !context.attack_event {
            return Some(Err(cursor.fail(
                "an attack trigger whose declared attack names `that attacking player`",
            )));
        }
        return Some(
            cursor
                .consume_phrase(PlayerAnaphor::ThatAttackingPlayer.words())
                .map(|()| {
                    (
                        PerformerNode::TurnPlayer,
                        VerbAgreement::ThirdPersonSingular,
                    )
                }),
        );
    }
    if let Some(anaphor) = player_anaphor_at(cursor) {
        // Without a player binding, `that player` is the player the previous
        // action named through its object; it is resolved from that object
        // when the action resolves (last known information, CR 608.2h).
        // `the chosen player` names a chosen player only, never an object's.
        if context.player_antecedent.is_none()
            && !context.event_player
            && !matches!(
                anaphor,
                PlayerAnaphor::TheChosenPlayer | PlayerAnaphor::ThatAttackingPlayer
            )
            && let Some((relation, object)) = context.object_player_antecedent
        {
            cursor.enter("clause.performer.object-player-anaphor");
            return Some(cursor.consume_phrase(anaphor.words()).map(|()| {
                (
                    PerformerNode::Player(PlayerEffectSubject::ObjectRelation { relation, object }),
                    VerbAgreement::ThirdPersonSingular,
                )
            }));
        }
        // `Whenever a source an opponent controls deals damage to you, that
        // player sacrifices a permanent` (CR 109.4, 120.1): the other player
        // the event's source relation named is the source's controller the
        // damage record keeps, as `that source's controller` reads it.
        if context.player_antecedent.is_none()
            && !context.event_player
            && anaphor == PlayerAnaphor::ThatPlayer
        {
            let frame = super::installed_binding_environment(cursor).frame;
            if frame.damage_source && frame.damage_source_other_player {
                cursor.enter("clause.performer.damage-source-player");
                return Some(cursor.consume_phrase(anaphor.words()).map(|()| {
                    (
                        PerformerNode::DamageSourceController,
                        VerbAgreement::ThirdPersonSingular,
                    )
                }));
            }
        }
        return Some(single(recognize_player_effect_subject(
            cursor,
            PlayerBinding(usize::MAX),
            context.player_antecedent,
            context.event_player,
        )));
    }
    if defending_player_starts(cursor) {
        return Some(single(recognize_defending_player_subject(
            cursor,
            context.defending_player,
        )));
    }
    // `that source's controller VERBs` (CR 120.1): the controller of the
    // source of the triggering damage the event records.
    if damage_source_controller_at(cursor) {
        return Some(recognize_damage_source_controller(cursor));
    }
    // `that spell or ability's controller VERBs` (CR 115.1, 110.2): the
    // controller of the stack object the targeting event records.
    if targeting_controller_at(cursor) {
        return Some(recognize_targeting_controller(cursor));
    }
    // `the exiled card's owner VERBs` (CR 607.2a, 108.3): the player of an
    // object a definite description names.
    if described_object_relation_starts(cursor) {
        return Some(recognize_described_object_relation(cursor));
    }
    // `Xantcha's controller loses 2 life`, `Gandalf's owner shuffles him
    // into their library` (CR 201.5, 108.3, 109.4): the source named by its
    // own printed name in the possessive, the same object `this creature's`
    // names.
    // Inside a quoted granted ability the name names the granting card, not
    // the object the ability is on (CR 201.5); that frame keeps its own
    // reading.
    if let Some(end) = super::possessive_source_name_end(cursor)
        && !inside_quoted_text(cursor)
        && cursor
            .token_slice(end, end + 1)
            .first()
            .is_some_and(|token| written_player_relation(&token.raw).is_some())
    {
        return Some(single(recognize_source_name_relation(
            cursor,
            end,
            declaration,
        )));
    }
    // `her controller loses 3 life`, `his owner VERBs` (CR 109.4, 108.3):
    // the personal possessive of a named object (a planeswalker or legendary
    // creature) is the possessive `its` of the same antecedent; a player has
    // neither a controller nor an owner, so the pronoun never names one.
    if personal_possessive_relation_at(cursor) {
        return Some(single(recognize_personal_possessive_relation(
            cursor,
            context,
            declaration,
        )));
    }
    if object_related_player_head_length(cursor).is_some() {
        let start = cursor.checkpoint();
        let subject =
            recognize_object_related_player_subject(cursor, context.object_antecedent.clone())
                .or_else(|failure| {
                    // `you may exile target artifact. If you do, its
                    // controller gains control of this enchantment` (CR
                    // 608.2c): without a nearer antecedent in the outcome
                    // body, the possessive names the one permanent target
                    // the producing instruction declared
                    // (`with_prior_step_target`), as the body's pronouns do.
                    let prior = super::installed_binding_environment(cursor)
                        .frame
                        .prior_step_target
                        .filter(|_| context.object_antecedent.is_none());
                    let Some(prior) = prior else {
                        return Err(failure);
                    };
                    let failed_at = cursor.checkpoint();
                    cursor.rollback(start);
                    cursor.enter("clause.performer.prior-step-target-relation");
                    recognize_object_related_player_subject(
                        cursor,
                        Some(ObjectSubjectAntecedent {
                            reference: super::PermanentEffectReference::Target(prior.binding),
                            selector: Some(prior.selector),
                        }),
                    )
                    .map_err(|_| {
                        cursor.rollback(failed_at);
                        failure
                    })
                });
        // `its owner shuffles it into their library`, `this creature's owner
        // shuffles it ...`: the possessor is the antecedent of the
        // performer's predicate. Only an effect program's performer slot
        // (which declares) reads a predicate after its subject here.
        if declaration.is_some()
            && let Ok(player) = &subject
        {
            super::publish_performer_possessor(cursor, player);
        }
        return Some(single(subject));
    }
    None
}

/// `they` / `that player` / `the player` naming the other player who
/// performed the producing instruction of the outcome being read (CR
/// 608.2c), which the outcome parent publishes
/// (`FrameBindings::prior_step_performer`). A player the body's own scope
/// binds (a declared or inherited player target) stays the antecedent;
/// without a published performer nothing is claimed here.
fn prior_step_performer_at(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
) -> Option<MachineResult<(PerformerNode, VerbAgreement)>> {
    if context.player_antecedent.is_some() {
        return None;
    }
    let they = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("they"))
        && !cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("each"));
    let anaphor = player_anaphor_at(cursor).filter(|anaphor| {
        matches!(
            anaphor,
            PlayerAnaphor::ThatPlayer | PlayerAnaphor::ThePlayer
        )
    });
    if !they && anaphor.is_none() {
        return None;
    }
    let player = super::installed_binding_environment(cursor)
        .frame
        .prior_step_performer?;
    cursor.enter("clause.performer.prior-step-performer");
    let read = match anaphor {
        Some(anaphor) if !they => cursor
            .consume_phrase(anaphor.words())
            .map(|()| VerbAgreement::ThirdPersonSingular),
        _ => cursor.consume("they").map(|()| VerbAgreement::Base),
    };
    Some(read.map(|agreement| (PerformerNode::Player(player), agreement)))
}

/// The player a target set the immediately preceding action declared
/// introduces through its set constraint: `Choose two target creatures
/// controlled by the same player. That player ...` (CR 108.4, 115.1,
/// 608.2c). Every declared permanent has that one controller, so `that
/// player` is the controller of the declared set (read as one player by the
/// runtime, which the constraint guarantees). Any other declaration
/// introduces no player and the reader's diagnostic stands.
pub(in crate::oracle::canonical) fn same_controller_set_player(
    effects: &[super::LocalEffectNode],
) -> Option<(ObjectPlayerRelation, super::PermanentEffectReference)> {
    let effect_index = effects.len().checked_sub(1)?;
    let super::LocalEffectNode::Choose(choice) = effects.last()? else {
        return None;
    };
    let [slot] = choice.permanent_targets()?.slots.as_slice() else {
        return None;
    };
    let predicate = match &slot.selector {
        super::TargetSelector::Object(predicate)
        | super::TargetSelector::ControlledObject { predicate, .. } => predicate,
        _ => return None,
    };
    let (_, constraints) = predicate.split_set_constraints()?;
    constraints
        .contains(&super::ObjectQualifier::SameController)
        .then_some((
            ObjectPlayerRelation::Controller,
            super::PermanentEffectReference::TargetSet(super::TargetBinding {
                effect_index,
                slot_index: 0,
            }),
        ))
}

/// Whether an unclosed quotation mark precedes the cursor in its tokens.
fn inside_quoted_text(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut quoted = false;
    for token in cursor.token_slice(0, cursor.position()) {
        match token.raw.as_str() {
            "\"" => quoted = !quoted,
            "\u{201c}" => quoted = true,
            "\u{201d}" => quoted = false,
            _ => {}
        }
    }
    quoted
}

/// `NAME's controller|owner`: the player related to the ability's source,
/// named by its own printed name; `end` is the token after the genitive.
fn recognize_source_name_relation(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
    declaration: Option<PlayerBinding>,
) -> MachineResult<PlayerEffectSubject> {
    cursor.enter("clause.performer.source-name-relation");
    cursor.advance_to(end)?;
    let relation = cursor
        .peek()
        .and_then(written_player_relation)
        .ok_or_else(|| cursor.fail("`owner` or `controller` after the source's name"))?;
    cursor.advance_to(end + 1)?;
    let player = PlayerEffectSubject::ObjectRelation {
        relation,
        object: super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf),
    };
    if declaration.is_some() {
        super::publish_performer_possessor(cursor, &player);
    }
    Ok(player)
}

/// `her|his controller|owner` at the cursor (two tokens). Lexical
/// lookahead only.
fn personal_possessive_relation_at(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("her") || raw.eq_ignore_ascii_case("his"))
        && cursor
            .peek_ahead(1)
            .and_then(written_player_relation)
            .is_some()
}

/// `her|his controller|owner`: the object-related player the possessive
/// `its` names at the same position, read by the shared object-relation
/// reader over a view of the tokens where the pronoun is written `its`
/// (equal length, indices and spans). Without an object antecedent the
/// shared reader fails explicitly, as it does for `its`.
fn recognize_personal_possessive_relation(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
    declaration: Option<PlayerBinding>,
) -> MachineResult<PlayerEffectSubject> {
    cursor.enter("clause.performer.personal-possessive");
    let at = cursor.position();
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    replace_word(&mut tokens[at], "its");
    let mut view = cursor.with_tokens(&tokens);
    let player =
        recognize_object_related_player_subject(&mut view, context.object_antecedent.clone())?;
    cursor.require(
        view.position() == at + 2,
        "`her|his controller|owner` read as the two-token possessive relation",
    )?;
    cursor.advance_to(view.position())?;
    if declaration.is_some() {
        super::publish_performer_possessor(cursor, &player);
    }
    Ok(player)
}

/// `a player of your choice` / `an opponent of your choice` / `another
/// player of your choice` at the cursor (five tokens): the population the
/// controller chooses one player from. Lexical lookahead only.
fn chosen_player_of_your_choice_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<PlayerSetReferenceNode> {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    if !(is(2, "of") && is(3, "your") && is(4, "choice")) {
        return None;
    }
    if is(0, "a") && is(1, "player") {
        Some(PlayerSetReferenceNode::EachPlayer)
    } else if is(0, "an") && is(1, "opponent") {
        Some(PlayerSetReferenceNode::OpponentsOfAbilityController)
    } else if is(0, "another")
        && is(1, "player")
        && !super::installed_binding_environment(cursor)
            .frame
            .event_player
    {
        // Every player but the ability controller, the same population `each
        // other player` names without an event's player (CR 102.1).
        Some(PlayerSetReferenceNode::OpponentsOfAbilityController)
    } else {
        None
    }
}

/// `that spell or ability's controller` at the cursor (five tokens).
/// Lexical lookahead only.
fn targeting_controller_at(cursor: &OracleTokenCursor<'_>) -> bool {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    is(0, "that")
        && is(1, "spell")
        && is(2, "or")
        && cursor
            .peek_ahead(3)
            .and_then(genitive_base)
            .is_some_and(|base| base == "ability")
        && is(4, "controller")
}

/// `that spell or ability's controller` (CR 115.1, 110.2): the player who
/// controls the spell or ability that made the event's object a target. The
/// targeting event's record binds that player as the event's player
/// (`engine/targeting_triggers.rs`); outside a targeting event the stack
/// object has no antecedent and the subject fails here.
fn recognize_targeting_controller(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.targeting-controller");
    let environment = super::installed_binding_environment(cursor);
    cursor.advance_to(cursor.position() + 5)?;
    cursor.require(
        environment.frame.targeting_stack,
        "a targeting event that records the spell or ability (`becomes the target of a spell or ability`)",
    )?;
    Ok((
        PerformerNode::Player(PlayerEffectSubject::EventPlayer),
        VerbAgreement::ThirdPersonSingular,
    ))
}

/// `that source's controller|owner` at the cursor (three tokens): the
/// genitive of the damage source a damage event names. Lexical lookahead
/// only; the frame proves the source.
pub(in crate::oracle::canonical) fn damage_source_controller_at(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    // `the source's controller` restates the one source a damage prevention
    // names (CR 615.5); any other event is restated with `that`.
    cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("that")
            || (raw.eq_ignore_ascii_case("the") && super::prevented_damage_is_bound(cursor))
    }) && cursor
        .peek_ahead(1)
        .and_then(genitive_base)
        .is_some_and(|base| base == "source")
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| written_player_relation(raw).is_some())
}

/// `that source's controller` (CR 120.1, 603.2): the player who controlled
/// the source of the triggering damage as it dealt that damage. Only a
/// damage event whose record is one source's damage binds it
/// (`FrameBindings::damage_source`); anywhere else the source has no
/// antecedent and the subject fails here. A source's owner is not recorded
/// by the event (a spell source may have left every zone), so `owner` fails
/// explicitly instead of being read as the controller.
pub(in crate::oracle::canonical) fn recognize_damage_source_controller(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.damage-source-controller");
    let environment = super::installed_binding_environment(cursor);
    let relation = cursor.peek_ahead(2).and_then(written_player_relation);
    cursor.advance_to(cursor.position() + 3)?;
    cursor.require(
        environment.frame.damage_source,
        "a damage event that records its source (`whenever a source deals damage to ...`)",
    )?;
    cursor.require(
        relation == Some(ObjectPlayerRelation::Controller),
        "the controller of the damage source, which the damage event records",
    )?;
    Ok((
        PerformerNode::DamageSourceController,
        VerbAgreement::ThirdPersonSingular,
    ))
}

/// The width of a description of the turn's player at the cursor: `the
/// active player`, `the attacking player` (CR 102.1, 506.2) or `the player
/// whose turn it is`. Lexical lookahead only.
fn turn_player_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !word(0, "the") {
        return None;
    }
    if (word(1, "active") || word(1, "attacking")) && word(2, "player") {
        return Some(3);
    }
    (word(1, "player") && word(2, "whose") && word(3, "turn") && word(4, "it") && word(5, "is"))
        .then_some(6)
}

/// `the VERBed NOUN's owner|controller` at the cursor: a definite
/// description written as a genitive and followed by the player relation.
/// Lexical lookahead only; the shared description reader proves the object.
fn described_object_relation_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| super::ActionResultVerb::from_word(raw).is_some())
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| genitive_base(raw).is_some())
        && cursor
            .peek_ahead(3)
            .is_some_and(|raw| written_player_relation(raw).is_some())
}

/// `the exiled card's owner` (CR 607.2a, 108.3): the shared definite
/// description reader (`definite_object_description.rs`) reads the object
/// over a view of the same tokens whose genitive noun is its base noun
/// (equal length, indices and spans), bounded at that noun; the relation
/// follows. The performer is the owner of the card a linked exile of the
/// source exiled; a card in exile has no controller (CR 108.4a). Any other
/// described object (an earlier action's result, a cost-paid object) has no
/// player the runtime records for it and fails here explicitly.
fn recognize_described_object_relation(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.described-object-relation");
    let noun = cursor.position() + 2;
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    let base = tokens
        .get(noun)
        .and_then(|token| genitive_base(&token.raw))
        .ok_or_else(|| cursor.fail("a genitive noun closing the definite description"))?;
    replace_word(&mut tokens[noun], &base);
    let environment = super::installed_binding_environment(cursor);
    let mut view = cursor.with_tokens(&tokens);
    let description = view.bounded(noun + 1, |phrase| {
        super::recognize_definite_object_description(phrase, &environment)
    })?;
    cursor.advance_to(view.position())?;
    cursor.enter("clause.performer.described-object-relation.relation");
    let relation = cursor
        .peek()
        .and_then(written_player_relation)
        .ok_or_else(|| cursor.fail("`owner` or `controller` after the described object"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("clause.performer.described-object-relation.object");
    cursor.require(
        description.object == super::DescribedObject::LinkedExile,
        "the card a linked exile of the source exiled (`the exiled card`), whose owner the runtime reads",
    )?;
    cursor.require(
        relation == ObjectPlayerRelation::Owner,
        "the owner of the exiled card: a card in exile has no controller (CR 108.4a)",
    )?;
    Ok((
        PerformerNode::LinkedExileOwner,
        VerbAgreement::ThirdPersonSingular,
    ))
}

/// `they` naming one player: exactly the player `that player` names at the
/// same position, read by the shared player-subject reader over a view of
/// the tokens where `they` is written `that player` (one more token, every
/// earlier index and span unchanged). The cursor then advances past `they`
/// only; the verb takes the base form.
fn recognize_singular_they(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.singular-they");
    let at = cursor.position();
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    let Some(written) = tokens.get(at).cloned() else {
        return Err(cursor.fail("`they`"));
    };
    let mut noun = written;
    replace_word(&mut tokens[at], "that");
    replace_word(&mut noun, "player");
    tokens.insert(at + 1, noun);
    let mut view = cursor.with_tokens(&tokens);
    let player = view.bounded(at + 2, |subject| {
        recognize_player_effect_subject(
            subject,
            PlayerBinding(usize::MAX),
            context.player_antecedent,
            context.event_player,
        )
    })?;
    cursor.require(
        view.position() == at + 2,
        "`they` read as the one player `that player` names",
    )?;
    cursor.consume("they")?;
    Ok((PerformerNode::Player(player), VerbAgreement::Base))
}

/// The width of a plural player anaphor at the cursor, from its lowercase
/// head words: `those players|opponents [each]` or `they each`. Lexical
/// lookahead only.
fn plural_player_anaphor_width(head: &[String]) -> Option<(usize, VerbAgreement)> {
    let word = |offset: usize| head.get(offset).map_or("", String::as_str);
    if word(0) == "those" && matches!(word(1), "players" | "opponents") {
        return Some((if word(2) == "each" { 3 } else { 2 }, VerbAgreement::Base));
    }
    // The distributive partitive agrees with `each`: `Each of them searches
    // their library`, `each of those players draws a card`.
    if word(0) == "each" && word(1) == "of" {
        if word(2) == "them" {
            return Some((3, VerbAgreement::ThirdPersonSingular));
        }
        if word(2) == "those" && matches!(word(3), "players" | "opponents") {
            return Some((4, VerbAgreement::ThirdPersonSingular));
        }
        return None;
    }
    (word(0) == "they" && word(1) == "each").then_some((2, VerbAgreement::Base))
}

/// `those players [each]`, `they each` (CR 608.2c): every member of the
/// player set the immediately preceding action named performs the clause in
/// turn order (a population is read again, declared players are the same
/// declaration); the verb takes the base form. Without such a set the
/// anaphor has no antecedent and fails here, never as another player.
fn recognize_plural_player_anaphor(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
    width: usize,
    agreement: VerbAgreement,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.player-set-anaphor");
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("clause.performer.player-set-anaphor.antecedent");
    let performer = cursor.require_value(
        context.player_set_antecedent.clone(),
        "a player set the preceding action named (`each opponent`, `two target players`) for `those players`",
    )?;
    Ok((performer, agreement))
}

/// The population read so far, restricted by a relative clause when one
/// follows (`each player who controls the most lands`, `each player other
/// than its controller`). The restriction is the shared player-set grammar
/// (`player_set.rs`); a restriction it does not type is the clause's failure.
fn restricted_population(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PerformerContext,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    if !super::player_relative_clause_starts(cursor) {
        return Ok((
            PerformerNode::Population {
                players,
                excluding_controller,
            },
            VerbAgreement::ThirdPersonSingular,
        ));
    }
    cursor.enter("clause.performer.restricted-population");
    let relative = super::PlayerRelativeContext {
        player_antecedent: context.player_antecedent,
        event_player: context.event_player,
        object_antecedent: context.object_antecedent.clone(),
        performance_producer: context.performance_producer,
    };
    let query = super::recognize_player_population_restriction(
        cursor,
        players,
        excluding_controller,
        &relative,
    )?;
    Ok((
        PerformerNode::FilteredPopulation(Box::new(query)),
        VerbAgreement::ThirdPersonSingular,
    ))
}

/// `the player to your left|right` at the cursor (five tokens). Only the
/// ability controller's neighbor is a performer here; `to their left` names
/// a member of an enclosing iteration and is not read.
pub(in crate::oracle::canonical) fn seat_neighbor_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<SeatDirection> {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    if !(is(0, "the") && is(1, "player") && is(2, "to") && is(3, "your")) {
        return None;
    }
    if is(4, "left") {
        Some(SeatDirection::Left)
    } else if is(4, "right") {
        Some(SeatDirection::Right)
    } else {
        None
    }
}

/// True when the cursor starts a counted player target list followed by
/// the distributive `each` (`two target players each`, `any number of
/// target opponents each`). A single declared player is not this subject.
fn declared_players_each_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let at = |offset: usize, words: &[&str]| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| words.iter().any(|word| raw.eq_ignore_ascii_case(word)))
    };
    !at(0, &["target"])
        && (1..6).any(|offset| {
            at(offset, &["target"])
                && at(offset + 1, &["players", "opponents"])
                && at(offset + 2, &["each"])
        })
}

/// `COUNT target players|opponents each`: one declaration of several target
/// players (CR 115.1, 601.2c) whose members each perform the clause; the
/// verb after `each` takes the base form. The count is the shared target
/// count (a literal, `up to N`, `X` or `any number of`); one target player
/// is the singular performer's, never this distributive subject.
fn recognize_declared_players(
    cursor: &mut OracleTokenCursor<'_>,
    declaration: PlayerBinding,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.declared-players");
    let target =
        super::recognize_target_list_with_counts(cursor, super::TargetCountSupport::Expressed)?;
    cursor.enter("clause.performer.declared-players.kind");
    cursor.require(
        matches!(
            target.slots.as_slice(),
            [slot] if matches!(slot.selector, super::TargetSelector::Player(_))
                && !slot.exclude_source
                && (slot.count.is_some() || slot.cardinality.maximum > 1)
        ),
        "one declaration of several target players",
    )?;
    cursor.enter("clause.performer.declared-players.each");
    cursor.consume("each")?;
    Ok((
        PerformerNode::DeclaredPlayers {
            target,
            binding: declaration,
        },
        VerbAgreement::Base,
    ))
}

/// True when the cursor starts `up to one target player|opponent` followed
/// by neither a genitive nor the distributive `each`. Lexical lookahead
/// only; the shared target list proves the declaration.
fn optional_declared_player_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    is(0, "up")
        && is(1, "to")
        && is(2, "one")
        && is(3, "target")
        && (is(4, "player") || is(4, "opponent"))
        && !is(5, "each")
}

/// `up to one target player|opponent` (CR 115.1, 601.2c): one declaration
/// whose bounds are zero and one player. It is the declared-players
/// performer with a singular verb: the declared player performs the clause,
/// and a declaration of no player is an empty performance. A plural or
/// restricted slot is no such subject and fails here.
fn recognize_optional_declared_player(
    cursor: &mut OracleTokenCursor<'_>,
    declaration: PlayerBinding,
) -> MachineResult<(PerformerNode, VerbAgreement)> {
    cursor.enter("clause.performer.optional-declared-player");
    let target = super::recognize_target_list(cursor)?;
    cursor.enter("clause.performer.optional-declared-player.kind");
    cursor.require(
        matches!(
            target.slots.as_slice(),
            [slot] if matches!(slot.selector, super::TargetSelector::Player(_))
                && !slot.exclude_source
                && slot.count.is_none()
                && slot.player_restriction.is_none()
                && slot.cardinality.minimum == 0
                && slot.cardinality.maximum == 1
        ),
        "one optional declaration of a single target player (`up to one target player`)",
    )?;
    Ok((
        PerformerNode::DeclaredPlayers {
            target,
            binding: declaration,
        },
        VerbAgreement::ThirdPersonSingular,
    ))
}

/// `its controller` / `its owner` at the cursor: the player of the object a
/// preposed `for each OBJECT VERBed this way` iterates. Lexical lookahead.
pub(in crate::oracle::canonical) fn affected_object_player_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<ObjectPlayerRelation> {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("its"))
        .then(|| cursor.peek_ahead(1).and_then(written_player_relation))
        .flatten()
}

/// The relation an object-related player subject writes before `of`.
fn written_player_relation(raw: &str) -> Option<ObjectPlayerRelation> {
    if raw.eq_ignore_ascii_case("owner") {
        Some(ObjectPlayerRelation::Owner)
    } else if raw.eq_ignore_ascii_case("controller") {
        Some(ObjectPlayerRelation::Controller)
    } else {
        None
    }
}

/// True when the cursor starts `the owner|controller of target ...` (also
/// `another target`, `up to one other target`) or its
/// genitive word order `target NOUN's owner|controller`: a player subject
/// that declares the object it is related to.
pub(in crate::oracle::canonical) fn object_relation_declaration_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| written_player_relation(raw).is_some())
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
        && DECLARED_TARGET_OPENINGS.iter().any(|opening| {
            opening.iter().enumerate().all(|(index, word)| {
                cursor
                    .peek_ahead(3 + index)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            })
        }))
        || genitive_relation_head_offset(cursor).is_some()
}

/// The openings of one declared target phrase after `the owner of`: the
/// target list reads the determiner, the `other` exclusion of the source
/// (CR 115.1, 109.5) and the cardinality, and the declaration then requires
/// one target permanent.
const DECLARED_TARGET_OPENINGS: [&[&str]; 4] = [
    &["target"],
    &["another", "target"],
    &["up", "to", "one", "target"],
    &["up", "to", "one", "other", "target"],
];

/// The most tokens a declared target phrase spans before its genitive
/// head (`target nonland, nontoken artifact or creature's`).
const GENITIVE_TARGET_SPAN: usize = 10;

/// The noun of a written genitive (`creature's`, `permanent’s`), lowercase.
pub(in crate::oracle::canonical) fn genitive_base(raw: &str) -> Option<String> {
    let normalized = raw.to_ascii_lowercase();
    normalized
        .strip_suffix("'s")
        .or_else(|| normalized.strip_suffix("\u{2019}s"))
        .filter(|base| !base.is_empty())
        .map(str::to_string)
}

/// `target NOUN's owner|controller` at the cursor: the offset of the
/// genitive noun that closes the declared target phrase, when the next word
/// is the player relation. Lexical lookahead only; the target list proves
/// the phrase. A genitive naming anything else (`target creature's power`,
/// `target player's life total`) is no player subject.
pub(in crate::oracle::canonical) fn genitive_relation_head_offset(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("target"))
    {
        return None;
    }
    for offset in 1..GENITIVE_TARGET_SPAN {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "." | ";" | ":" | "(" | "\"" | "\u{201c}") {
            return None;
        }
        if genitive_base(raw).is_some() {
            return cursor
                .peek_ahead(offset + 1)
                .and_then(written_player_relation)
                .map(|_| offset);
        }
    }
    None
}

/// `target NOUN's owner|controller` (CR 108.3, 109.4, 115.1): the genitive
/// declares the same target as `the owner|controller of target NOUN`. The
/// shared target list reads the phrase over a view of the same tokens whose
/// genitive noun is its base noun (equal length, indices and spans), bounded
/// at that noun: the possessive scopes the whole coordinated target
/// (`target artifact or creature's owner`).
fn recognize_genitive_relation_subject(
    cursor: &mut OracleTokenCursor<'_>,
    offset: usize,
) -> MachineResult<(ObjectPlayerRelation, super::TargetListNode)> {
    cursor.enter("clause.performer.object-relation-declaration.genitive");
    let head = cursor.position() + offset;
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    let base = tokens
        .get(head)
        .and_then(|token| genitive_base(&token.raw))
        .ok_or_else(|| cursor.fail("a genitive noun closing the declared target"))?;
    replace_word(&mut tokens[head], &base);
    let mut view = cursor.with_tokens(&tokens);
    view.enter("clause.performer.object-relation-declaration.target");
    let targets = view.bounded(head + 1, |phrase| super::recognize_target_list(phrase))?;
    cursor.advance_to(view.position())?;
    cursor.enter("clause.performer.object-relation-declaration.relation");
    let relation = cursor
        .peek()
        .and_then(written_player_relation)
        .ok_or_else(|| cursor.fail("`owner` or `controller` after the genitive target"))?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok((relation, targets))
}

/// `the owner|controller of TARGET VERBs ...` or `TARGET's owner|controller
/// VERBs ...` (CR 108.3, 109.4, 115.1): the subject declares one target
/// permanent, and the player related to it performs the clause. The
/// declaration is the ordinary `choose target` instruction, so a later `it`
/// names the target; the caller continues the clause with the related player
/// as its performer. The subject must be followed by a finite verb of the
/// lexicon: a modal or a missing verb fails here, never silently.
pub(in crate::oracle::canonical) fn recognize_object_relation_declaration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ObjectPlayerRelation, super::ChooseInstructionNode)> {
    cursor.enter("clause.performer.object-relation-declaration");
    let (relation, targets) = if let Some(offset) = genitive_relation_head_offset(cursor) {
        recognize_genitive_relation_subject(cursor, offset)?
    } else {
        cursor.consume("the")?;
        let relation = cursor
            .peek()
            .and_then(written_player_relation)
            .ok_or_else(|| cursor.fail("`owner` or `controller`"))?;
        cursor.advance_to(cursor.position() + 1)?;
        cursor.consume("of")?;
        cursor.enter("clause.performer.object-relation-declaration.target");
        (relation, super::recognize_target_list(cursor)?)
    };
    cursor.enter("clause.performer.object-relation-declaration.kind");
    // `the owner of up to one target permanent` (CR 115.1, 601.2c): with no
    // target chosen the related player does not exist and performs nothing
    // (`engine/effect_performer.rs`); a plural declaration has no one player.
    cursor.require(
        matches!(
            targets.slots.as_slice(),
            [slot] if slot.cardinality.maximum == 1
                && slot.count.is_none()
                && super::selector_guarantees_permanent(&slot.selector)
        ),
        "one target permanent (`target` or `up to one target`) whose owner or controller performs the clause",
    )?;
    cursor.enter("clause.performer.object-relation-declaration.verb");
    cursor.require(
        cursor.peek().is_some_and(|raw| {
            lookup_verb(raw, &super::ALL_LEMMAS)
                .is_some_and(|(_, forms)| forms.contains(&super::VerbForm::ThirdPersonSingular))
        }),
        "a finite verb performed by the declared object's player",
    )?;
    Ok((
        relation,
        super::ChooseInstructionNode {
            chooser: super::ChooserNode::Controller,
            domain: super::ChoiceDomainNode::PermanentTargets(targets),
        },
    ))
}

/// The predicate tokens read as the performer's own instruction: the verb at
/// `verb` in the lexicon base form (after checking the subject's
/// agreement), and the performer's pronouns of its sentence in the second
/// person (`they control`, `their hand`). Spans and indices stay the
/// original ones, so every diagnostic points at the written text.
pub(in crate::oracle::canonical) fn person_shifted_tokens(
    cursor: &OracleTokenCursor<'_>,
    agreement: VerbAgreement,
    subject: &str,
) -> MachineResult<Vec<RecognizedEntity>> {
    let mut cursor = cursor.clone();
    cursor.enter("clause.performer.verb");
    // `PLAYER can't VERB ...` (CR 101.2): the prohibition is the
    // performer's own; the modal keeps its place and takes the bare verb.
    let prohibition = cursor
        .peek()
        .and_then(super::lookup_auxiliary)
        .is_some_and(|(auxiliary, _)| auxiliary == super::Auxiliary::Cannot);
    if prohibition {
        cursor.advance_to(cursor.position() + 1)?;
    }
    let required = if prohibition {
        super::VerbForm::Base
    } else {
        agreement.form()
    };
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a verb after the performer"))?;
    let Some((entry, forms)) = lookup_verb(raw, &super::ALL_LEMMAS) else {
        return Err(clause_verb_unsupported(&cursor, subject));
    };
    cursor.require(
        forms.contains(&required),
        &format!(
            "`{}`, the verb form its subject requires",
            entry.surface(required)
        ),
    )?;
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    let verb = cursor.position();
    replace_word(&mut tokens[verb], entry.surface(super::VerbForm::Base));
    let mut depth = 0usize;
    let mut quoted = false;
    let mut after_coordinator = false;
    // `of their choice` already names the acting player as the chooser
    // (CR 101.4); the shared choice marker reads it as written. Any other
    // `their choice` (`on their choice of the top or bottom of their
    // library`) is the performer's own possessive and shifts like the rest.
    let chooser_marker = tokens
        .windows(3)
        .enumerate()
        .filter(|(_, triple)| {
            triple[0].raw.eq_ignore_ascii_case("of")
                && triple[1].raw.eq_ignore_ascii_case("their")
                && triple[2].raw.eq_ignore_ascii_case("choice")
        })
        .map(|(index, _)| index + 1)
        .collect::<Vec<_>>();
    let written = tokens
        .iter()
        .map(|token| token.raw.clone())
        .collect::<Vec<_>>();
    for (index, token) in tokens.iter_mut().enumerate().skip(verb + 1) {
        if chooser_marker.contains(&index) {
            continue;
        }
        // A verb coordinated with the performer's verb (`searches ..., then
        // shuffles and puts ...`, `searches ..., puts it ...`) has the same
        // subject and agreement; it is read in the base form like the head
        // verb. Only a verb form of that agreement is rewritten.
        let coordinated = std::mem::take(&mut after_coordinator);
        match token.raw.as_str() {
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ if quoted => {}
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "." if depth == 0 => break,
            raw if depth == 0 && raw.eq_ignore_ascii_case("they") => replace_word(token, "you"),
            raw if depth == 0 && raw.eq_ignore_ascii_case("their") => replace_word(token, "your"),
            // `PLAYER may have SOURCE deal 4 damage to them`: the objective
            // of the performer's singular `they` as the damage recipient
            // (CR 120.1) is the performer, `you` in its person. Any other
            // `them` may name an object set and stays.
            raw if depth == 0
                && raw.eq_ignore_ascii_case("them")
                && damage_recipient_position(&written, index) =>
            {
                replace_word(token, "you")
            }
            // `Gandalf's owner shuffles him into their library`: the
            // gendered object pronoun of a named character object (Oracle
            // names every player `they`) is the object pronoun `it`, read
            // by the same object readers against the same antecedents.
            raw if depth == 0 && raw.eq_ignore_ascii_case("him") => replace_word(token, "it"),
            // The objective `her` (`shuffles her into their library`) is
            // read by the shared gendered-pronoun reading; the possessive
            // determiner (`her hand`) is not an object pronoun and stays.
            raw if depth == 0
                && raw.eq_ignore_ascii_case("her")
                && super::objective_her_before(written.get(index + 1).map(String::as_str)) =>
            {
                replace_word(token, "it")
            }
            raw if depth == 0
                && (raw.eq_ignore_ascii_case("and")
                    || raw.eq_ignore_ascii_case("then")
                    || raw == ",") =>
            {
                after_coordinator = true;
            }
            raw if depth == 0 && coordinated && agreement != VerbAgreement::Base => {
                if let Some((entry, forms)) = lookup_verb(raw, &super::ALL_LEMMAS)
                    && forms.contains(&agreement.form())
                    && !forms.contains(&super::VerbForm::Base)
                {
                    replace_word(token, entry.surface(super::VerbForm::Base));
                }
            }
            _ => {}
        }
    }
    Ok(tokens)
}

/// True when the word at `index` is the recipient slot of a damage clause:
/// it follows `damage to` (`deal 4 damage to them`, `deal damage to them
/// equal to ...`).
fn damage_recipient_position(written: &[String], index: usize) -> bool {
    index >= 2
        && written[index - 1].eq_ignore_ascii_case("to")
        && written[index - 2].eq_ignore_ascii_case("damage")
}

/// True when the `you` at `offset` is the player relation of a declared
/// target noun phrase (`target permanent you control`, `another target
/// creature you own`): `you` is followed by the relation verb and the noun
/// phrase it closes began at `target`, with no clause verb between them.
fn declared_target_controller_relation(tokens: &[RecognizedEntity], offset: usize) -> bool {
    let raw = |index: usize| tokens.get(index).map(|token| token.raw.as_str());
    if !raw(offset).is_some_and(|word| word.eq_ignore_ascii_case("you"))
        || !raw(offset + 1).is_some_and(|word| {
            ["control", "controls", "own", "owns"]
                .iter()
                .any(|relation| word.eq_ignore_ascii_case(relation))
        })
    {
        return false;
    }
    for index in (0..offset).rev() {
        let word = raw(index).unwrap_or("");
        if word.eq_ignore_ascii_case("target") {
            return true;
        }
        if matches!(word, "." | ";" | ":" | "\"" | "\u{201c}" | "\u{201d}")
            || lookup_verb(word, &super::ALL_LEMMAS).is_some()
        {
            return false;
        }
    }
    false
}

/// The possessive at `offset` opens `POSSESSIVE opponents` in the pool of a
/// permanent choice (`chooses a creature from among permanents your
/// opponents control`): the clause's verb is the choice and only the pool's
/// noun phrase stands between `from among` and the possessive.
fn choice_pool_possessive(tokens: &[RecognizedEntity], offset: usize) -> bool {
    let is = |index: usize, word: &str| {
        tokens
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(word))
    };
    if !(is(0, "chooses") || is(0, "choose")) || !is(offset + 1, "opponents") {
        return false;
    }
    let Some(among) = (1..offset).rev().find(|index| is(*index, "among")) else {
        return false;
    };
    is(among - 1, "from")
        && tokens[among..offset].iter().all(|token| {
            !matches!(token.raw.as_str(), "." | ";" | "," | ":")
                && lookup_verb(&token.raw, &super::ALL_LEMMAS).is_none()
        })
}

/// The written token reclassified as `word` by the shared tokenizer.
fn replace_word(token: &mut RecognizedEntity, word: &str) {
    if let Some(class) = recognize_entities(word).into_iter().next() {
        token.category = class.category;
        token.token_type = class.token_type;
    }
    token.raw = word.to_string();
}

/// A short subject description for diagnostics.
pub(in crate::oracle::canonical) fn performer_description(
    performer: &PerformerNode,
) -> &'static str {
    match performer {
        PerformerNode::Population { .. } => "a player population (`each player`)",
        PerformerNode::Player(PlayerEffectSubject::DeclaredTarget { .. }) => {
            "a declared target player"
        }
        PerformerNode::Player(_) => "a player other than the controller",
        PerformerNode::Chosen { .. } => "a player chosen on resolution (`an opponent`)",
        PerformerNode::DeclaredPlayers { .. } | PerformerNode::BoundPlayers(_) => {
            "declared target players (`two target players each`)"
        }
        PerformerNode::EachAffectedObject { .. } => {
            "the player of each affected object (`its controller` after `for each`)"
        }
        PerformerNode::FilteredPopulation(_) => {
            "a restricted player population (`each player who ...`)"
        }
        PerformerNode::SeatNeighbor(_) => "a seat neighbor (`the player to your left`)",
        PerformerNode::LinkedExileOwner => {
            "the owner of a linked exiled card (`the exiled card's owner`)"
        }
        PerformerNode::DamageSourceController => {
            "the controller of the damage source (`that source's controller`)"
        }
        PerformerNode::TurnPlayer => "the active player (`the player whose turn it is`)",
        PerformerNode::EnchantedPlayer => "the player the source Aura enchants",
    }
}

/// A written `you` in the tokens the performed action consumed
/// (`from..to`) names the ability's controller, which the performer's
/// instruction would read as the performer itself: that reading is
/// ambiguous and fails explicitly. Quoted abilities (CR 113.1) are their own
/// scope: their `you` is the controller of the object that has them.
/// Tokens after the action (`, then you draw a card`) are not its own.
/// The controller relation of a declared target (`gains control of target
/// permanent you control`) is not ambiguous: the ability's controller
/// declares every target while the ability is put on the stack (CR 601.2c,
/// 602.2b), before any player performs the action.
pub(in crate::oracle::canonical) fn controller_reference_failure(
    cursor: &OracleTokenCursor<'_>,
    from: usize,
    to: usize,
) -> Option<super::super::MachineFailure> {
    let mut quoted = false;
    let tokens = cursor.token_slice(from, to);
    for (offset, token) in tokens.iter().enumerate() {
        match token.raw.as_str() {
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ if quoted => {}
            _ if declared_target_controller_relation(tokens, offset) => {}
            // `from among permanents your opponents control`: the choice
            // keeps this pool as the ability controller's own
            // (`ObjectChoiceNode::controllers_pool`).
            raw if raw.eq_ignore_ascii_case("your") && choice_pool_possessive(tokens, offset) => {}
            // The chooser's own opponents would be read as that same pool.
            raw if raw.eq_ignore_ascii_case("their") && choice_pool_possessive(tokens, offset) => {
                let mut at = cursor.clone();
                at.enter("clause.performer.chooser-opponents");
                return Some(at.fail_with_span(
                    "a choice pool of the ability controller's opponents, not of the chooser's",
                    token.index,
                    token.span_start,
                    token.span_end,
                    token.raw.clone(),
                ));
            }
            raw if ["you", "your", "yours", "you've"]
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word)) =>
            {
                let mut at = cursor.clone();
                at.enter("clause.performer.controller-reference");
                return Some(at.fail_with_span(
                    "a performer clause without `you`, which would name the performer instead of the ability's controller",
                    token.index,
                    token.span_start,
                    token.span_end,
                    token.raw.clone(),
                ));
            }
            _ => {}
        }
    }
    None
}
