//! One quantified player subject shared by a coordinated list of player
//! actions (`each player sacrifices a creature, discards a card, and loses 4
//! life`). The list ends before any connector not followed by another player
//! action verb, so `and you gain 2 life` stays with the enclosing sequence.
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::{
    ActingSubject,
    player_discard::{PlayerDiscardEffectNode, recognize_player_discard_action_fragment},
    player_subject::{PlayerBinding, PlayerEffectSubject},
};
use super::{
    EffectRecognitionContext, LifeActionNode, NumericExpression, PlayerHandVerb,
    PlayerSacrificeActionNode, PlayerSetReferenceNode, SubjectVerbAgreement, VerbAgreement,
    player_hand_verb_at, recognize_draw_action_fragment, recognize_mill_action_fragment,
    recognize_player_hand_action, recognize_player_sacrifice_action,
    recognize_player_set_reference, recognize_supplied_life_action, supplied_life_action_starts,
};
use crate::oracle::canonical::automata::VerbLemma;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum QuantifiedPlayerAction {
    Life(LifeActionNode),
    Discard(PlayerDiscardEffectNode),
    Sacrifice(PlayerSacrificeActionNode),
    Draw(NumericExpression),
    Mill(NumericExpression),
    /// `discards|reveals their hand`: the same whole-hand child as singular
    /// subjects; no single hand becomes an observed collection here.
    Hand(PlayerHandVerb),
    /// `gets N KIND counter(s)`: the singular subjects' counters child.
    Counters(super::PlayerCountersNode),
    /// `[secretly] votes for OPTION or OPTION` (CR 701.38a): one choice
    /// procedure of the whole population, never a per-member primitive; it
    /// is the list's only action (`choice_procedure.rs`).
    Vote(super::VoteNode),
    /// `gain KEYWORDS DURATION` (CR 702.11d, 702.18d): each member's own
    /// player keyword grant, read by the singular subjects' status child.
    Status(super::PlayerStatusAction),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct QuantifiedPlayerActionNode {
    pub players: PlayerSetReferenceNode,
    /// `each other player`: the population minus the ability controller.
    pub excluding_controller: bool,
    /// Ordered actions of the one shared subject. Each action is completed by
    /// every player of the population before the next begins (CR 608.2c).
    pub actions: Vec<QuantifiedPlayerAction>,
}

/// A third-person action verb of the list: a lexicon lemma read by the
/// shared clause, or `draws` (draw is not yet a lexicon lemma).
fn quantified_lemma_at(cursor: &OracleTokenCursor<'_>) -> Option<VerbLemma> {
    [VerbLemma::Discard, VerbLemma::Sacrifice, VerbLemma::Mill]
        .into_iter()
        .find(|lemma| {
            crate::oracle::canonical::automata::lemma_at(
                cursor,
                *lemma,
                VerbAgreement::ThirdPersonSingular,
            )
        })
}

fn is_quantified_action_verb(cursor: &OracleTokenCursor<'_>) -> bool {
    quantified_lemma_at(cursor).is_some()
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("draws"))
}

/// A verb that continues the shared subject's list: an ordinary action verb,
/// a whole-hand verb (`reveals their hand`) or a life clause. A claimed life
/// clause starts the item in any agreement; the item reports a mismatch.
fn quantified_action_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    is_quantified_action_verb(cursor)
        || super::vote_action_starts(cursor)
        || super::player_counters_follow(cursor)
        || player_hand_verb_at(cursor, VerbAgreement::ThirdPersonSingular).is_some()
        || supplied_life_action_starts(cursor, VerbAgreement::ThirdPersonSingular)
}

/// True when the cursor starts `each opponent|player|other player` followed
/// by a verb this parent supports. Opponents keep their historical claim.
pub(in crate::oracle::canonical) fn quantified_player_action_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    if !is(0, "each") {
        return false;
    }
    if is(1, "opponent") {
        return true;
    }
    let verb_offset = if is(1, "player") {
        2
    } else if is(1, "other") && is(2, "player") {
        3
    } else if let Some((_, width)) = super::partitive_player_population_width(cursor) {
        // `each of your opponents`, `each of that player's opponents`.
        width
    } else {
        return false;
    };
    let mut verb = cursor.clone();
    verb.advance_to(verb.position() + verb_offset).is_ok() && quantified_action_starts(&verb)
}

pub(in crate::oracle::canonical) fn recognize_quantified_player_action(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<QuantifiedPlayerActionNode> {
    cursor.enter("effect.quantified-player.quantifier");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("each")),
        "`each` before the quantified player action",
    )?;
    let other = cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("other"));
    let (players, excluding_controller) = if other {
        cursor.enter("player-set.other");
        let population = super::each_other_player_population(cursor);
        cursor.consume_phrase(&["each", "other", "player"])?;
        population
    } else {
        (recognize_player_set_reference(cursor)?, false)
    };
    cursor.enter("effect.quantified-player.subject");
    // A vote is the population's one procedure (CR 701.38a): each voter's
    // choice is tallied before any later instruction, so it takes no list.
    if super::vote_action_starts(cursor) {
        let vote = super::recognize_vote_action(cursor)?;
        cursor.enter("effect.quantified-player.vote.complete");
        cursor.require(
            !cursor.peek().is_some_and(|raw| {
                raw == "," || raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("then")
            }),
            "the end of the vote: a vote is its population's only action",
        )?;
        return Ok(QuantifiedPlayerActionNode {
            players,
            excluding_controller,
            actions: vec![QuantifiedPlayerAction::Vote(vote)],
        });
    }
    // Each member performs the action: a distributive `they` in its operands
    // names that member (`loses 1 life for each creature they control`).
    let mut actions = vec![super::read_with_acting_player(cursor, |action| {
        recognize_quantified_action(action, context)
    })?];
    loop {
        let checkpoint = cursor.checkpoint();
        cursor.enter("effect.quantified-player.list-separator");
        let comma = cursor.peek().is_some_and(|raw| raw == ",");
        if comma {
            cursor.consume(",")?;
        }
        // `and` or `then` (CR 608.2c: the order is the written order either
        // way; each action still completes for every player before the next).
        let and = cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("then"));
        if and {
            let connector = cursor.peek().expect("checked connector").to_string();
            cursor.consume(&connector)?;
        }
        // A separator belongs to this list only before another action verb;
        // any other continuation (`you`, a new clause) is the enclosing
        // sequence's, so the subject's scope ends here.
        if (!comma && !and) || !quantified_action_starts(cursor) {
            cursor.rollback(checkpoint);
            break;
        }
        // A later action may restate what each member's preceding action
        // produced (`then draws that many cards`, CR 608.2c, 101.4).
        actions.push(super::read_member_step_action(cursor, |cursor| {
            super::read_with_acting_player(cursor, |action| {
                recognize_quantified_action(action, context)
            })
        })?);
    }
    cursor.enter("effect.quantified-player.complete");
    Ok(QuantifiedPlayerActionNode {
        players,
        excluding_controller,
        actions,
    })
}

fn recognize_quantified_action(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<QuantifiedPlayerAction> {
    cursor.enter("effect.quantified-player.action");
    if player_hand_verb_at(cursor, VerbAgreement::ThirdPersonSingular).is_some() {
        return recognize_player_hand_action(cursor, VerbAgreement::ThirdPersonSingular)
            .map(QuantifiedPlayerAction::Hand);
    }
    // The population is the subject of a life clause; after a causative
    // `have` it takes the bare verb (`have each opponent lose 1 life`).
    let life_agreement = match context.subject_verb_agreement {
        SubjectVerbAgreement::Finite => VerbAgreement::ThirdPersonSingular,
        SubjectVerbAgreement::BareInfinitive => VerbAgreement::Base,
    };
    if let Some(life) = recognize_supplied_life_action(cursor, life_agreement, None)? {
        return Ok(QuantifiedPlayerAction::Life(life));
    }
    if super::player_counters_follow(cursor) {
        return super::recognize_player_counters_fragment(cursor, life_agreement)
            .map(QuantifiedPlayerAction::Counters);
    }
    let verb = cursor.peek().map(str::to_ascii_lowercase);
    Ok(match (quantified_lemma_at(cursor), verb.as_deref()) {
        (Some(VerbLemma::Discard), _) => {
            QuantifiedPlayerAction::Discard(recognize_player_discard_action_fragment(
                cursor,
                PlayerEffectSubject::Bound(PlayerBinding(0)),
                ActingSubject::THIRD_SINGULAR,
            )?)
        }
        (Some(VerbLemma::Sacrifice), _) => {
            QuantifiedPlayerAction::Sacrifice(recognize_player_sacrifice_action(cursor)?)
        }
        (_, Some("draws")) => QuantifiedPlayerAction::Draw(recognize_draw_action_fragment(
            cursor,
            VerbAgreement::ThirdPersonSingular,
            context,
        )?),
        (Some(VerbLemma::Mill), _) => QuantifiedPlayerAction::Mill(recognize_mill_action_fragment(
            cursor,
            VerbAgreement::ThirdPersonSingular,
        )?),
        _ => {
            return Err(cursor.fail(
                "a supported quantified player action (`gains`, `loses`, `discards`, `sacrifices`, `draws`, or `mills`)",
            ));
        }
    })
}

#[cfg(test)]
#[path = "quantified_player_action_tests.rs"]
mod tests;
