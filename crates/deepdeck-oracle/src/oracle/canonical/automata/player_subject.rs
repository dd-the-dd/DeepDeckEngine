use super::super::super::super::{MachineResult, OracleTokenCursor};
use super::super::super::{
    PermanentEffectReference, TargetCardinality, TargetListNode, TargetSelector,
    installed_binding_environment, recognize_defending_player, recognize_object_related_player,
    recognize_target_list, recognize_that_player,
};
pub(in crate::oracle::canonical) use super::super::super::{
    defending_player_starts, object_related_player_head_length,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerBinding(pub usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerEffectSubject {
    Controller,
    DeclaredTarget {
        target: TargetListNode,
        binding: PlayerBinding,
    },
    Bound(PlayerBinding),
    /// `that player` naming the player of the triggering event, such as the
    /// player dealt combat damage (CR 603.2). The event, not the effect
    /// program, binds this player; the runtime reads it as the triggering player.
    EventPlayer,
    /// `its controller` / `that creature's owner`: the player related to an
    /// object the parent already bound (CR 108.3 owner, 109.4 controller).
    /// The runtime reads the object's current or last known information.
    ObjectRelation {
        relation: ObjectPlayerRelation,
        object: PermanentEffectReference,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ObjectPlayerRelation {
    Controller,
    Owner,
    /// The player the object stored as it entered (`As this artifact
    /// enters, choose an opponent`, CR 614.12): `the chosen player` where
    /// no instruction of the program chose or declared one. Card
    /// composition binds it to the entry choice of the same face or refuses
    /// the ability (`entry_choice_binding.rs`).
    StoredChoice,
}

/// The singular object a parent proved as the antecedent of `its` / `that
/// NOUN's`, with the selector that declared it when it is a target.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ObjectSubjectAntecedent {
    pub reference: PermanentEffectReference,
    pub selector: Option<TargetSelector>,
}

/// The written form of a bound player anaphor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerAnaphor {
    /// `that player`.
    ThatPlayer,
    /// `the player` (not `the player who|with|whose ...`, a new description).
    ThePlayer,
    /// `that opponent`: the same antecedent, which is an opponent.
    ThatOpponent,
    /// `the chosen player`: the player an earlier instruction of the
    /// program chose or declared (`Choose target opponent. ... Then the
    /// chosen player loses X life`), else the player the source stored as
    /// it entered (CR 614.12); never the event's player.
    TheChosenPlayer,
    /// `that attacking player`: the player of an attack event (CR 506.2,
    /// 508.1), the event's own player only; never a program antecedent.
    ThatAttackingPlayer,
}

impl PlayerAnaphor {
    /// The written words of the anaphor.
    pub(in crate::oracle::canonical) fn words(self) -> &'static [&'static str] {
        match self {
            Self::ThatPlayer => &["that", "player"],
            Self::ThePlayer => &["the", "player"],
            Self::ThatOpponent => &["that", "opponent"],
            Self::TheChosenPlayer => &["the", "chosen", "player"],
            Self::ThatAttackingPlayer => &["that", "attacking", "player"],
        }
    }
}

/// The bound player anaphor at the cursor, if any. Lexical lookahead only;
/// the shared resolver proves its antecedent.
pub(in crate::oracle::canonical) fn player_anaphor_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<PlayerAnaphor> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(0, "that") && word(1, "player") {
        Some(PlayerAnaphor::ThatPlayer)
    } else if word(0, "that") && word(1, "attacking") && word(2, "player") {
        Some(PlayerAnaphor::ThatAttackingPlayer)
    } else if word(0, "that") && word(1, "opponent") {
        Some(PlayerAnaphor::ThatOpponent)
    } else if word(0, "the") && word(1, "chosen") && word(2, "player") {
        Some(PlayerAnaphor::TheChosenPlayer)
    } else if word(0, "the")
        && word(1, "player")
        && !["who", "with", "whose", "that", "to", "on", "of"]
            .iter()
            .any(|word_after| word(2, word_after))
    {
        Some(PlayerAnaphor::ThePlayer)
    } else {
        None
    }
}

/// `the chosen player` at the cursor, or its possessive (`the chosen
/// player's hand`). Lexical lookahead only.
pub(in crate::oracle::canonical) fn chosen_player_starts(
    cursor: &OracleTokenCursor<'_>,
    possessive: bool,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "the")
        && word(1, "chosen")
        && if possessive {
            word(2, "player's") || word(2, "player’s")
        } else {
            word(2, "player")
        }
}

/// `enchanted player` / `enchanted opponent` at the cursor, or its
/// possessive (CR 303.4): the player an Aura is attached to. Lexical
/// lookahead only.
pub(in crate::oracle::canonical) fn enchanted_player_starts(
    cursor: &OracleTokenCursor<'_>,
    possessive: bool,
) -> bool {
    let nouns: &[&str] = if possessive {
        &["player's", "player’s", "opponent's", "opponent’s"]
    } else {
        &["player", "opponent"]
    };
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("enchanted"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| nouns.iter().any(|noun| raw.eq_ignore_ascii_case(noun)))
}

/// `the chosen player` or its possessive: the player an earlier instruction
/// of the program chose or declared, read by the shared `that player`
/// resolver over a view of the same tokens after the article, else the
/// player the ability's source stored as it entered (CR 614.12).
pub(in crate::oracle::canonical) fn recognize_chosen_player(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &super::super::super::BindingEnvironment,
) -> MachineResult<super::super::super::BoundPlayerReference> {
    cursor.enter("player-subject.chosen-player");
    cursor.consume("the")?;
    if environment.player.is_none() && environment.player_target.is_none() {
        cursor.enter("player-subject.chosen-player.stored");
        cursor.consume("chosen")?;
        cursor.require(
            cursor.peek().is_some_and(|raw| {
                ["player", "player's", "player’s"]
                    .iter()
                    .any(|noun| raw.eq_ignore_ascii_case(noun))
            }),
            "`player` after `the chosen`",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(super::super::super::BoundPlayerReference::ObjectRelation {
            relation: ObjectPlayerRelation::StoredChoice,
            object: PermanentEffectReference::Source(
                super::super::super::LocalObjectReference::SourceSelf,
            ),
        });
    }
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    let at = cursor.position();
    reclassify(&mut tokens[at], "that");
    if let Some(noun) = tokens.get_mut(at + 1) {
        reclassify(noun, "player");
    }
    let mut view = cursor.with_tokens(&tokens);
    let reference = recognize_that_player(&mut view, environment)?;
    cursor.advance_to(view.position())?;
    Ok(reference)
}

/// The written token reclassified as `word` by the shared tokenizer.
fn reclassify(token: &mut crate::oracle::model::RecognizedEntity, word: &str) {
    if let Some(class) = crate::oracle::syntax::recognize_entities(word)
        .into_iter()
        .next()
    {
        token.category = class.category;
        token.token_type = class.token_type;
    }
    token.raw = word.to_string();
}

/// The written token reclassified as `word` for a view of equal length and
/// spans (`target opponent's` read by the declared-player reader as `target
/// opponent`).
pub(in crate::oracle::canonical::automata) fn reclassify_token(
    token: &mut crate::oracle::model::RecognizedEntity,
    word: &str,
) {
    reclassify(token, word);
}

/// `defending player` in an attack trigger (CR 506.2), resolved by the shared
/// binding environment.
pub(in crate::oracle::canonical::automata) fn recognize_defending_player_subject(
    cursor: &mut OracleTokenCursor<'_>,
    available: bool,
) -> MachineResult<PlayerEffectSubject> {
    recognize_defending_player(cursor, available).map(|reference| {
        reference
            .into_effect_subject()
            .expect("`defending player` is the event's player")
    })
}

/// Reads an action's operands with its acting player installed: the
/// distributive `they` / `that player` without another antecedent names
/// the player of the action being read (`BindingEnvironment::acting_player`).
/// The parent calls it only when that player is not the ability's
/// controller and its lowering substitutes the player slot.
pub(in crate::oracle::canonical::automata) fn with_acting_player<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.acting_player = true;
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let result = read(cursor);
    cursor.replace_binding_environment(enclosing);
    result
}

/// The objects whose controller and owner the runtime reads, live or as
/// last known information (CR 608.2h): a declared target, the source, its
/// attached permanent, the event's permanent, the entering permanent, the
/// other combatant of a block, or a result that is still a permanent.
fn relation_readable(reference: PermanentEffectReference) -> bool {
    match reference {
        PermanentEffectReference::Observed(observed) => matches!(
            observed,
            super::super::super::TypedObservedEventObject::EventPermanent
                | super::super::super::TypedObservedEventObject::EnteringPermanent
                | super::super::super::TypedObservedEventObject::CombatCounterpart
        ),
        PermanentEffectReference::TargetSet(_) => false,
        PermanentEffectReference::ActionResult(result) => result.permanent,
        _ => true,
    }
}

/// The object of `its|that NOUN's controller|owner` (CR 108.3, 109.4) when
/// no lexical antecedent proves it, named by the shared resolvers of the
/// binding environment the program installed: `its` is the event's subject
/// (`whenever enchanted creature attacks, its controller ...`, the subject
/// a bare `it` names); `that NOUN's` is the object the nominal anaphor `that
/// NOUN` names, read for its last known information (`whenever this
/// creature blocks a creature, that creature's controller ...` names the
/// other combatant). A lexical antecedent that has the nominal keeps the
/// ordinary reading; `None` leaves the caller's diagnostic.
pub(in crate::oracle::canonical::automata) fn unbound_relation_object(
    cursor: &OracleTokenCursor<'_>,
    antecedent: Option<&ObjectSubjectAntecedent>,
    nominal: Option<super::super::super::TargetNominal>,
) -> Option<PermanentEffectReference> {
    let environment = installed_binding_environment(cursor);
    let Some(nominal) = nominal else {
        if antecedent.is_some() || environment.local_object_scope {
            return None;
        }
        return environment
            .frame
            .event_object
            .as_ref()
            .filter(|slot| slot.subject && !slot.departed)
            .map(|slot| slot.reference)
            .filter(|reference| relation_readable(*reference));
    };
    if antecedent.is_some_and(|antecedent| {
        antecedent.selector.as_ref().is_some_and(|selector| {
            super::super::super::selector_names_nominals(selector, &[nominal])
        })
    }) {
        return None;
    }
    super::super::super::resolve_nominal_antecedent(&environment, &[nominal], true)
        .ok()
        .filter(|reference| relation_readable(*reference))
}

/// `its controller|owner` / `that NOUN's controller|owner` (CR 108.3,
/// 109.4), resolved by the shared binding environment.
pub(in crate::oracle::canonical::automata) fn recognize_object_related_player_subject(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<ObjectSubjectAntecedent>,
) -> MachineResult<PlayerEffectSubject> {
    // The frame's event object is read from the environment the enclosing
    // program installed; the lexical antecedent is the caller's, else the
    // singular object that environment publishes.
    let environment = installed_binding_environment(cursor);
    let antecedent = antecedent.or(environment.object);
    let reference = recognize_object_related_player(
        cursor,
        antecedent.as_ref(),
        environment.frame.event_object.as_ref(),
        false,
    )?;
    reference
        .into_effect_subject()
        .ok_or_else(|| cursor.fail("a player relation with an effect-subject lowering"))
}

/// Recognizes a player acting as the subject of an effect. `that player`
/// resolves only to the exact binding supplied by the parent, or, without a
/// local antecedent, to the player of a triggering event that names one
/// (`event_player`); it never opens a new target declaration implicitly.
pub(in crate::oracle::canonical::automata) fn recognize_player_effect_subject(
    cursor: &mut OracleTokenCursor<'_>,
    declared_target_binding: PlayerBinding,
    antecedent: Option<PlayerBinding>,
    event_player: bool,
) -> MachineResult<PlayerEffectSubject> {
    recognize_player_reference_subject(
        cursor,
        declared_target_binding,
        antecedent,
        event_player,
        SubjectReading::default(),
    )
}

/// The same subject in a clause-performer slot, where a declared target
/// player may carry a relative restriction (`target player who lost life
/// this turn loses 1 life`, `target opponent who was dealt damage this turn
/// discards a card`, CR 115.1): the slot keeps the restriction's typed
/// predicate, and the sequence lowers it as the declaration's member
/// restriction (`lower_target_slot_candidates`). A restriction the shared
/// player-target restriction grammar does not type fails there.
pub(in crate::oracle::canonical::automata) fn recognize_restricted_player_effect_subject(
    cursor: &mut OracleTokenCursor<'_>,
    declared_target_binding: PlayerBinding,
    antecedent: Option<PlayerBinding>,
    event_player: bool,
) -> MachineResult<PlayerEffectSubject> {
    recognize_player_reference_subject(
        cursor,
        declared_target_binding,
        antecedent,
        event_player,
        SubjectReading {
            keeps_object_antecedent: false,
            player_restrictions: true,
        },
    )
}

/// How a parent reads its player subject: whether `that player` keeps the
/// lexical object antecedent (an operand), and whether a declared target
/// player may carry a relative restriction its parent lowers.
#[derive(Clone, Copy, Debug, Default)]
struct SubjectReading {
    keeps_object_antecedent: bool,
    player_restrictions: bool,
}

/// The same player reader inside an operand (`search that player's
/// library`): no clause-layer performer slot reads the lexical object
/// antecedent there, so `that player` keeps it and names the controller
/// another player's declared permanent names (`Destroy target creature an
/// opponent controls. Search that player's library ...`, CR 109.4).
pub(in crate::oracle::canonical::automata) fn recognize_operand_player_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerEffectSubject> {
    recognize_player_reference_subject(
        cursor,
        PlayerBinding(usize::MAX),
        None,
        false,
        SubjectReading {
            keeps_object_antecedent: true,
            player_restrictions: false,
        },
    )
}

fn recognize_player_reference_subject(
    cursor: &mut OracleTokenCursor<'_>,
    declared_target_binding: PlayerBinding,
    antecedent: Option<PlayerBinding>,
    event_player: bool,
    reading: SubjectReading,
) -> MachineResult<PlayerEffectSubject> {
    let keeps_object_antecedent = reading.keeps_object_antecedent;
    cursor.enter("player-subject.start");
    let Some(first) = cursor.peek_token().cloned() else {
        return Err(cursor.fail("`you`, a player target, or bound `that player`"));
    };

    if first.raw.eq_ignore_ascii_case("you") {
        cursor.enter("player-subject.controller");
        cursor.consume("you")?;
        cursor.enter("player-subject.complete");
        return Ok(PlayerEffectSubject::Controller);
    }

    if first.raw.eq_ignore_ascii_case("target") {
        cursor.enter("player-subject.target");
        let target = if reading.player_restrictions {
            super::super::super::recognize_target_list_with_player_restrictions(
                cursor,
                super::super::super::TargetCountSupport::Literal,
            )?
        } else {
            recognize_target_list(cursor)?
        };
        cursor.enter("player-subject.target.validation");
        cursor.require(
            matches!(
                target.slots.as_slice(),
                [slot]
                    if matches!(&slot.selector, TargetSelector::Player(_))
                        && slot.cardinality == TargetCardinality::EXACTLY_ONE
            ),
            "exactly one target player or opponent",
        )?;
        cursor.enter("player-subject.complete");
        return Ok(PlayerEffectSubject::DeclaredTarget {
            target,
            binding: declared_target_binding,
        });
    }

    if let Some(written) = player_anaphor_at(cursor) {
        // The environment the enclosing program installed (its frame, the
        // event object whose controller `that player` names (CR 109.4), and
        // the player antecedents it publishes), with the bindings this
        // caller proved. A lexical object antecedent stays with the clause
        // layer's performer slot.
        let mut environment = installed_binding_environment(cursor);
        if !keeps_object_antecedent {
            environment.object = None;
        }
        // The subject names the acting player; it is never its own operand.
        environment.acting_player = false;
        environment.frame.event_player |= event_player;
        if antecedent.is_some() {
            environment.player = antecedent;
        }
        // `the player` / `that opponent` name the same antecedent as `that
        // player` (the opponent being one the antecedent already is): the
        // shared resolver reads them over a view of the same tokens whose
        // words are `that player` (equal length, indices and spans).
        let reference = match written {
            PlayerAnaphor::ThatPlayer => recognize_that_player(cursor, &environment)?,
            PlayerAnaphor::ThePlayer | PlayerAnaphor::ThatOpponent => {
                let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
                let at = cursor.position();
                reclassify(&mut tokens[at], "that");
                reclassify(&mut tokens[at + 1], "player");
                let mut view = cursor.with_tokens(&tokens);
                let reference = recognize_that_player(&mut view, &environment)?;
                cursor.advance_to(view.position())?;
                reference
            }
            // `the chosen player` names a program antecedent, else the
            // player the source stored as it entered.
            PlayerAnaphor::TheChosenPlayer => recognize_chosen_player(cursor, &environment)?,
            // `that attacking player` names the player the attack event
            // records (CR 506.2): it requires an attack trigger whose event
            // records exactly one player, and no program antecedent can
            // take its place.
            // The event player of an attack is the attacked player, never
            // the attacker: the performer slot reads the active player.
            PlayerAnaphor::ThatAttackingPlayer => {
                cursor.enter("player-subject.attacking-player");
                return Err(cursor.fail(
                    "`that attacking player` as the performer of its clause (the active player, CR 506.2)",
                ));
            }
        };
        return reference
            .into_effect_subject()
            .ok_or_else(|| cursor.fail("a player relation with an effect-subject lowering"));
    }

    Err(cursor.fail_with_span(
        "`you`, a player target, or bound `that player`",
        first.index,
        first.span_start,
        first.span_end,
        first.raw,
    ))
}
