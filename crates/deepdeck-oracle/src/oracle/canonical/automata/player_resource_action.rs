//! Player resource cells of the player subject x verb table: the acting
//! player's floating mana, the counters on that player and that player's life
//! total exchanged with another numeric value (CR 106.4, 122.1, 701.12).
//!
//! Each cell is one typed frame read after a player subject the caller
//! resolved (`target player`, `that player`, `each player`, the performer's
//! person-shifted subject, the imperative controller). The cell never reads
//! its own subject except where the written operand names the player whose
//! value is exchanged (`exchange target opponent's life total with ...`,
//! `exchange life totals with target opponent`): the exchange is symmetric,
//! so its canonical subject is the player the operand declares and the other
//! party is the instruction's controller (CR 701.12c).
//!
//! ```text
//! ResourceCell := Lose "all" "unspent" "mana"
//!               | Lose "all" COUNTER_NAME "counters"
//!               | Exchange "life" "totals" "with" PLAYER
//! PairExchange := "two" "target" "players" Exchange "life" "totals"
//!               | Exchange LIFE_OWNER "life" "total" "with" SOURCE_STAT
//! LIFE_OWNER   := "your" | "target" ("player's" | "opponent's")
//! SOURCE_STAT  := "this" NOUN's ("power" | "toughness") | NAME's ("power" | "toughness")
//! ```
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::player_subject::{
    reclassify_token, recognize_player_effect_subject,
};
use super::{
    LocalObjectReference, NumericExpression, NumericObjectProperty, PlayerBinding,
    PlayerEffectSubject, VerbAgreement, recognize_player_counter_name,
    recognize_source_name_possessive_property, recognize_source_object_property,
    source_name_possessive_property_starts,
};
use crate::oracle::canonical::automata::{VerbLemma, lookup_verb, verb_entry};
use crate::oracle::counter_name::CounterName;

/// One resource cell of the acting player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerResourceAction {
    /// `lose(s) all unspent mana` (CR 106.4): the acting player's mana pool
    /// empties now; mana an effect lets a player keep between steps is lost
    /// too, because this instruction is not the end of a step.
    LoseUnspentMana,
    /// `lose(s) all KIND counters` (CR 122.1): every counter of that kind is
    /// removed from the acting player.
    LoseAllCounters(CounterName),
    /// `exchange life totals with PLAYER` (CR 701.12c): the acting player and
    /// the instruction's controller exchange life totals. Each gains or loses
    /// the life needed to equal the other's previous total.
    ExchangeLifeTotalsWithController,
    /// `exchange PLAYER's life total with SOURCE's power|toughness` (CR
    /// 701.12g): the acting player's life total and that characteristic of
    /// the ability's source trade values. The life total changes by gains or
    /// losses; the characteristic is set by a layer-7b effect (CR 613.4b).
    ExchangeLifeTotalWithSourceStat(ExchangedStat),
    /// `two target players exchange life totals` (CR 701.12c): the acting
    /// subject is one declaration of exactly two target players, who
    /// exchange life totals with each other. The reciprocal verb has no
    /// `with` partner; the pair is the subject's own target slot.
    ExchangeLifeTotalsWithinDeclaredPair,
}

/// The characteristic a life total is exchanged with (CR 701.12g).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ExchangedStat {
    Power,
    Toughness,
}

impl ExchangedStat {
    /// The runtime name of the characteristic.
    pub(in crate::oracle::canonical) fn ir_name(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::Toughness => "toughness",
        }
    }
}

/// The acting player of a resource cell and the cell. The player differs
/// from the supplied subject only for an exchange whose operand declares the
/// player whose life total is exchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerResourceFrame {
    pub player: PlayerEffectSubject,
    pub action: PlayerResourceAction,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn verb_at(cursor: &OracleTokenCursor<'_>, lemma: VerbLemma) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| lookup_verb(raw, &[lemma]).is_some())
}

/// `target player's|opponent's` at `offset`: the possessive of a declared
/// player target.
fn possessive_target_player_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "target")
        && cursor.peek_ahead(offset + 1).is_some_and(|raw| {
            let raw = raw.replace('\u{2019}', "'").to_ascii_lowercase();
            raw == "player's" || raw == "opponent's"
        })
}

/// Lexical lookahead for a resource cell at the cursor, in any agreement
/// (the reader checks the subject's). `false` makes no claim.
pub(in crate::oracle::canonical) fn player_resource_action_follows(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if verb_at(cursor, VerbLemma::Lose) && word_at(cursor, 1, "all") {
        if word_at(cursor, 2, "unspent") && word_at(cursor, 3, "mana") {
            return true;
        }
        let mut probe = cursor.clone();
        return probe.advance_to(probe.position() + 2).is_ok()
            && recognize_player_counter_name(&mut probe).is_ok()
            && probe
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("counters"));
    }
    if !verb_at(cursor, VerbLemma::Exchange) {
        return false;
    }
    let life_total_at =
        |offset: usize| word_at(cursor, offset, "life") && word_at(cursor, offset + 1, "total");
    (word_at(cursor, 1, "life") && word_at(cursor, 2, "totals") && word_at(cursor, 3, "with"))
        || (word_at(cursor, 1, "your") && life_total_at(2))
        || (possessive_target_player_at(cursor, 1) && life_total_at(3))
}

/// Reads one resource cell after the subject the caller resolved. `form` is
/// the subject's agreement; `binding` is the declaration slot an operand
/// target player takes; `antecedent` and `event_player` resolve a bound
/// operand player (`with that player`).
pub(in crate::oracle::canonical) fn recognize_player_resource_fragment(
    cursor: &mut OracleTokenCursor<'_>,
    form: VerbAgreement,
    subject: PlayerEffectSubject,
    binding: PlayerBinding,
    antecedent: Option<PlayerBinding>,
    event_player: bool,
) -> MachineResult<PlayerResourceFrame> {
    if verb_at(cursor, VerbLemma::Lose) {
        cursor.enter("player-action.resource.lose");
        cursor.consume(verb_entry(VerbLemma::Lose).surface(form.form()))?;
        cursor.consume("all")?;
        if word_at(cursor, 0, "unspent") {
            cursor.enter("player-action.resource.unspent-mana");
            cursor.consume_phrase(&["unspent", "mana"])?;
            return Ok(PlayerResourceFrame {
                player: subject,
                action: PlayerResourceAction::LoseUnspentMana,
            });
        }
        cursor.enter("player-action.resource.counters");
        let counter = recognize_player_counter_name(cursor)?;
        cursor.consume("counters")?;
        return Ok(PlayerResourceFrame {
            player: subject,
            action: PlayerResourceAction::LoseAllCounters(counter),
        });
    }
    cursor.enter("player-action.resource.exchange");
    cursor.consume(verb_entry(VerbLemma::Exchange).surface(form.form()))?;
    if word_at(cursor, 0, "life") && word_at(cursor, 1, "totals") {
        // CR 701.12c: two players. The written partner becomes the acting
        // player; the subject must be the instruction's controller, whom
        // the runtime names as the other party (a performer substitutes it).
        cursor.enter("player-action.resource.exchange-life-totals");
        cursor.consume_phrase(&["life", "totals", "with"])?;
        cursor.require(
            subject == PlayerEffectSubject::Controller,
            "the instruction's controller exchanging life totals with one other player",
        )?;
        let partner = recognize_player_effect_subject(cursor, binding, antecedent, event_player)?;
        cursor.require(
            partner != PlayerEffectSubject::Controller,
            "a life-total exchange partner other than the controller",
        )?;
        return Ok(PlayerResourceFrame {
            player: partner,
            action: PlayerResourceAction::ExchangeLifeTotalsWithController,
        });
    }
    // CR 701.12g: one player's life total and one characteristic.
    cursor.enter("player-action.resource.exchange-life-total.owner");
    cursor.require(
        subject == PlayerEffectSubject::Controller,
        "an imperative exchange whose operand names the life total's player",
    )?;
    let player = if word_at(cursor, 0, "your") {
        cursor.consume("your")?;
        PlayerEffectSubject::Controller
    } else {
        cursor.require(
            possessive_target_player_at(cursor, 0),
            "`your` or a target player's possessive before `life total`",
        )?;
        // The possessive role word is read as its plain noun by the shared
        // declared-player reader over a view of equal length and spans.
        let at = cursor.position();
        let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
        let noun = if tokens[at + 1]
            .raw
            .to_ascii_lowercase()
            .starts_with("opponent")
        {
            "opponent"
        } else {
            "player"
        };
        reclassify_token(&mut tokens[at + 1], noun);
        let mut view = cursor.with_tokens(&tokens);
        let player = recognize_player_effect_subject(&mut view, binding, antecedent, event_player)?;
        cursor.require(
            view.position() == at + 2
                && matches!(player, PlayerEffectSubject::DeclaredTarget { .. }),
            "exactly one declared target player before `life total`",
        )?;
        cursor.advance_to(at + 2)?;
        player
    };
    cursor.enter("player-action.resource.exchange-life-total.with");
    cursor.consume_phrase(&["life", "total", "with"])?;
    cursor.enter("player-action.resource.exchange-life-total.stat");
    let stat = if source_name_possessive_property_starts(cursor) {
        recognize_source_name_possessive_property(cursor)?
    } else {
        recognize_source_object_property(cursor)?
    };
    let stat = match stat {
        NumericExpression::ObjectProperty {
            object: LocalObjectReference::SourceSelf,
            property: NumericObjectProperty::Power,
        } => ExchangedStat::Power,
        NumericExpression::ObjectProperty {
            object: LocalObjectReference::SourceSelf,
            property: NumericObjectProperty::Toughness,
        } => ExchangedStat::Toughness,
        _ => return Err(cursor.fail("the source's own power or toughness")),
    };
    Ok(PlayerResourceFrame {
        player,
        action: PlayerResourceAction::ExchangeLifeTotalWithSourceStat(stat),
    })
}

/// `two target players exchange life totals` at the cursor, the reciprocal
/// exchange of one declared pair (CR 701.12c). Lexical lookahead only; a
/// written `with` partner is the singular cell's.
pub(in crate::oracle::canonical) fn declared_player_pair_exchange_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "two")
        && word_at(cursor, 1, "target")
        && word_at(cursor, 2, "players")
        && cursor
            .peek_ahead(3)
            .is_some_and(|raw| lookup_verb(raw, &[VerbLemma::Exchange]).is_some())
        && word_at(cursor, 4, "life")
        && word_at(cursor, 5, "totals")
        && !word_at(cursor, 6, "with")
}

/// Reads `two target players exchange life totals`: one target declaration
/// of exactly two players (the shared target list) under `binding`, then
/// the base-form reciprocal verb. The plural subject takes the base form
/// in a finite clause and after a causative `have` alike.
pub(in crate::oracle::canonical) fn recognize_declared_player_pair_exchange(
    cursor: &mut OracleTokenCursor<'_>,
    binding: PlayerBinding,
) -> MachineResult<PlayerResourceFrame> {
    cursor.enter("player-action.resource.pair-exchange.subject");
    let target = super::recognize_target_list(cursor)?;
    cursor.require(
        matches!(
            target.slots.as_slice(),
            [slot] if matches!(slot.selector, super::TargetSelector::Player(_))
                && !slot.exclude_source
                && slot.count.is_none()
                && slot.cardinality.minimum == 2
                && slot.cardinality.maximum == 2
        ),
        "one declaration of exactly two target players",
    )?;
    cursor.enter("player-action.resource.pair-exchange.verb");
    cursor.consume(verb_entry(VerbLemma::Exchange).surface(VerbAgreement::Base.form()))?;
    cursor.consume_phrase(&["life", "totals"])?;
    Ok(PlayerResourceFrame {
        player: PlayerEffectSubject::DeclaredTarget { target, binding },
        action: PlayerResourceAction::ExchangeLifeTotalsWithinDeclaredPair,
    })
}
