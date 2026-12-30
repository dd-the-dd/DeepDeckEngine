//! Shared player populations independent of the action applied to them.
use super::super::{MachineResult, OracleTokenCursor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerSetReferenceNode {
    EachPlayer,
    OpponentsOfAbilityController,
    /// `each other opponent` after an event naming one opponent (`deals
    /// combat damage to an opponent, it deals that much damage to each other
    /// opponent`): the ability controller's opponents but the event's player
    /// (CR 102.3). Read only by `recognize_other_opponents_of_event_player`.
    OpponentsOtherThanEventPlayer,
    /// `each of that player's opponents` (CR 102.3): the opponents of the
    /// player the triggering event records, not the ability controller's.
    /// Read only by the partitive population reader, which proves the event
    /// player is the nearest player antecedent.
    OpponentsOfEventPlayer,
    /// `each other player` after an event that records one player
    /// (`Whenever a player casts ..., each other player draws a card`): every
    /// player but the event's player (CR 102.1, 603.2). Read only by the
    /// performer reader, which proves the trigger binds that player.
    PlayersOtherThanEventPlayer,
}

/// The population `each other player` names at the cursor (CR 102.1):
/// every player but the player the triggering event records when the
/// enclosing trigger binds one (`Whenever a player casts ..., each other
/// player draws a card`), otherwise every player but the ability controller.
/// Returns the population and whether it excludes the controller. When the
/// event's player is the controller (`Whenever you ...`) both readings name
/// the same players.
pub(in crate::oracle::canonical) fn each_other_player_population(
    cursor: &OracleTokenCursor<'_>,
) -> (PlayerSetReferenceNode, bool) {
    if super::installed_binding_environment(cursor)
        .frame
        .event_player
    {
        (PlayerSetReferenceNode::PlayersOtherThanEventPlayer, false)
    } else {
        (PlayerSetReferenceNode::EachPlayer, true)
    }
}

/// The width of a partitive player population at the cursor: `each of your
/// opponents` (4) or `each of that player's opponents` (5), with the
/// population it names. Lexical lookahead only; the possessor of the
/// second form is proved by [`recognize_partitive_player_population`].
/// `each of those players` (an anaphor of a declared or produced set) and
/// any other partitive are not this reader's.
pub(in crate::oracle::canonical) fn partitive_player_population_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(PlayerSetReferenceNode, usize)> {
    if !(word_at(cursor, 0, "each") && word_at(cursor, 1, "of")) {
        return None;
    }
    if word_at(cursor, 2, "your") && word_at(cursor, 3, "opponents") {
        return Some((PlayerSetReferenceNode::OpponentsOfAbilityController, 4));
    }
    let possessor = cursor
        .peek_ahead(3)
        .is_some_and(|raw| is_possessive_of(&raw.to_ascii_lowercase(), "player"));
    (word_at(cursor, 2, "that") && possessor && word_at(cursor, 4, "opponents"))
        .then_some((PlayerSetReferenceNode::OpponentsOfEventPlayer, 5))
}

/// `each of your opponents`, `each of that player's opponents` (CR 102.3):
/// the distributive partitive of a plural player population names every
/// member of the population, as `each opponent` does; the verb that follows
/// agrees with `each` (third person singular). `that player` must name the
/// player the triggering event records with no nearer player of the
/// program; otherwise the possessive has no antecedent and fails here.
pub(in crate::oracle::canonical) fn recognize_partitive_player_population(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerSetReferenceNode> {
    cursor.enter("player-set.partitive");
    let (players, width) = partitive_player_population_width(cursor).ok_or_else(|| {
        cursor.fail("`each of your opponents` or `each of that player's opponents`")
    })?;
    if players == PlayerSetReferenceNode::OpponentsOfEventPlayer {
        cursor.enter("player-set.partitive.possessor");
        let environment = super::installed_binding_environment(cursor);
        cursor.require(
            environment.frame.event_player
                && environment.player.is_none()
                && environment.player_target.is_none(),
            "the player the triggering event records as the possessor `that player's` names",
        )?;
    }
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("player-set.complete");
    Ok(players)
}

/// `each other opponent`. Lexical lookahead only.
pub(in crate::oracle::canonical) fn other_opponents_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "each") && word_at(cursor, 1, "other") && word_at(cursor, 2, "opponent")
}

/// `each other opponent`: `other` excludes the opponent the triggering
/// event names, so the frame must bind an event player; without one the
/// phrase has no antecedent and fails here.
pub(in crate::oracle::canonical) fn recognize_other_opponents_of_event_player(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerSetReferenceNode> {
    cursor.enter("player-set.other-opponent");
    cursor.consume_phrase(&["each", "other", "opponent"])?;
    cursor.enter("player-set.other-opponent.antecedent");
    cursor.require(
        super::installed_binding_environment(cursor)
            .frame
            .event_player,
        "an event player that `each other opponent` excludes",
    )?;
    Ok(PlayerSetReferenceNode::OpponentsOtherThanEventPlayer)
}

pub(in crate::oracle::canonical) fn recognize_player_set_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerSetReferenceNode> {
    if partitive_player_population_width(cursor).is_some() {
        return recognize_partitive_player_population(cursor);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each"))
    {
        cursor.enter("player-set.quantifier");
        cursor.consume("each")?;
        cursor.enter("player-set.role");
        let role = if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("opponent"))
        {
            cursor.consume("opponent")?;
            PlayerSetReferenceNode::OpponentsOfAbilityController
        } else {
            cursor.consume("player")?;
            PlayerSetReferenceNode::EachPlayer
        };
        cursor.enter("player-set.complete");
        return Ok(role);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("players"))
    {
        cursor.enter("player-set.role");
        cursor.consume("players")?;
        cursor.enter("player-set.complete");
        return Ok(PlayerSetReferenceNode::EachPlayer);
    }
    // Preserve the historical opponent reader's states and failure boundary.
    cursor.enter("player-set.possessor");
    cursor.consume("your")?;
    cursor.enter("player-set.role");
    cursor.consume("opponents")?;
    cursor.enter("player-set.complete");
    Ok(PlayerSetReferenceNode::OpponentsOfAbilityController)
}

#[cfg(test)]
#[path = "player_set_tests.rs"]
mod tests;

/// A zone holder is access scope, never an ownership predicate or target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ZoneHolderQueryNode {
    Player(super::LocalPlayerReference),
    Players(PlayerSetReferenceNode),
    /// `that player's`, `their`, `its controller's`, `defending player's`,
    /// `target opponent's` (CR 108.3, 109.4, 115.1, 400.1): the one player
    /// another reference names. It is the same related-player node an
    /// object query's controller relation carries (`creatures that player
    /// controls`): a bound player is the binding environment's, a declared
    /// player is a target of the action that reads the query. The holder
    /// relation stays access scope; it never tests the cards' owner.
    Related(super::RelatedPlayer),
}

pub(in crate::oracle::canonical) fn recognize_zone_holder_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ZoneHolderQueryNode> {
    cursor.enter("query.zone.holder");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
    {
        cursor.consume("your")?;
        Ok(ZoneHolderQueryNode::Player(
            super::LocalPlayerReference::Controller,
        ))
    } else if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("all"))
    {
        cursor.consume("all")?;
        // `all players' hands`: the same population named by its holders.
        if let Some(players) = cursor
            .peek()
            .filter(|raw| {
                raw.eq_ignore_ascii_case("players'") || raw.eq_ignore_ascii_case("players\u{2019}")
            })
            .map(str::to_owned)
        {
            cursor.consume(&players)?;
        }
        Ok(ZoneHolderQueryNode::Players(
            PlayerSetReferenceNode::EachPlayer,
        ))
    } else if {
        let mut lexical = cursor.clone();
        super::recognize_card_zone_atom(&mut lexical)
            .ok()
            .is_some_and(|zone| {
                cursor
                    .peek()
                    .is_some_and(|raw| !raw.eq_ignore_ascii_case(zone.ir_name()))
            })
    } {
        // A plural zone noun denotes the holder population. The zone child
        // owns the actual noun and proves its lexical kind.
        Ok(ZoneHolderQueryNode::Players(
            PlayerSetReferenceNode::EachPlayer,
        ))
    } else if let Some(holder) = recognize_population_zone_holder(cursor) {
        holder
    } else if let Some(holder) = recognize_related_zone_holder(cursor) {
        holder.map(ZoneHolderQueryNode::Related)
    } else {
        Err(cursor.fail("your zone or all player zones; zone targeting/selection requires an explicit typed producer"))
    }
}

/// The lowercase words at the cursor, for the lexical lookahead of a zone
/// holder (missing positions are empty).
fn holder_words(cursor: &OracleTokenCursor<'_>, count: usize) -> Vec<String> {
    (0..count)
        .map(|offset| cursor.peek_ahead(offset).unwrap_or("").to_ascii_lowercase())
        .collect()
}

/// `NOUN's` written with either apostrophe.
fn is_possessive_of(word: &str, noun: &str) -> bool {
    word.strip_suffix("'s")
        .or_else(|| word.strip_suffix("\u{2019}s"))
        .is_some_and(|base| base == noun)
}

/// True when a registered card zone noun starts `offset` tokens ahead.
fn zone_noun_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let mut lexical = cursor.clone();
    lexical.advance_to(lexical.position() + offset).is_ok()
        && super::recognize_card_zone_atom(&mut lexical).is_ok()
}

/// `each graveyard`, `each player's hand`, `each opponent's library` (CR
/// 400.1): the zone of every member of the population, the same holder as
/// `all graveyards` / `your opponents' graveyards`. `None` (nothing read)
/// for any other head.
fn recognize_population_zone_holder(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<MachineResult<ZoneHolderQueryNode>> {
    let words = holder_words(cursor, 2);
    if words[0] != "each" {
        return None;
    }
    let (width, players) = if is_possessive_of(&words[1], "player") {
        (2, PlayerSetReferenceNode::EachPlayer)
    } else if is_possessive_of(&words[1], "opponent") {
        (2, PlayerSetReferenceNode::OpponentsOfAbilityController)
    } else if zone_noun_at(cursor, 1) {
        (1, PlayerSetReferenceNode::EachPlayer)
    } else {
        return None;
    };
    cursor.enter("query.zone.holder.each");
    Some(
        cursor
            .advance_to(cursor.position() + width)
            .map(|()| ZoneHolderQueryNode::Players(players)),
    )
}

/// The token at `index` of `tokens` reclassified as `word` by the shared
/// tokenizer: a view of the same tokens (equal length, indices and spans)
/// in which a possessive holder reads as the player reference it restates.
fn reclassify_token(
    tokens: &mut [crate::oracle::model::RecognizedEntity],
    index: usize,
    word: &str,
) {
    if let Some(token) = tokens.get_mut(index) {
        if let Some(class) = crate::oracle::syntax::recognize_entities(word)
            .into_iter()
            .next()
        {
            token.category = class.category;
            token.token_type = class.token_type;
        }
        token.raw = word.to_string();
    }
}

/// The written form of a possessive player holder at the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelatedHolderHead {
    /// `their ZONE`: the distributive pronoun.
    Their,
    /// `that player's`, `that opponent's`.
    ThatPlayer,
    /// `defending player's`.
    DefendingPlayer,
    /// `the chosen player's`: the program's chosen player, else the player
    /// the source stored as it entered (CR 614.12), which every consumer,
    /// static or resolving, reads from the source.
    ChosenPlayer,
    /// `its controller's`, `that creature's owner's`, `this creature's
    /// controller's`: the relation word is `relation` tokens ahead.
    ObjectRelation { relation: usize },
    /// `target player's`, `target opponent's`.
    DeclaredTarget { opponent: bool },
}

/// The possessive player holder starting at the cursor. Lexical lookahead
/// only; the shared resolvers prove the player.
fn related_holder_head(cursor: &OracleTokenCursor<'_>) -> Option<RelatedHolderHead> {
    let words = holder_words(cursor, 4);
    let relation_possessive =
        |word: &str| is_possessive_of(word, "controller") || is_possessive_of(word, "owner");
    if words[0] == "their" && zone_noun_at(cursor, 1) {
        return Some(RelatedHolderHead::Their);
    }
    if words[0] == "that"
        && (is_possessive_of(&words[1], "player") || is_possessive_of(&words[1], "opponent"))
    {
        return Some(RelatedHolderHead::ThatPlayer);
    }
    if words[0] == "defending" && is_possessive_of(&words[1], "player") {
        return Some(RelatedHolderHead::DefendingPlayer);
    }
    if super::chosen_player_starts(cursor, true) {
        return Some(RelatedHolderHead::ChosenPlayer);
    }
    if words[0] == "target" {
        if is_possessive_of(&words[1], "player") {
            return Some(RelatedHolderHead::DeclaredTarget { opponent: false });
        }
        if is_possessive_of(&words[1], "opponent") {
            return Some(RelatedHolderHead::DeclaredTarget { opponent: true });
        }
    }
    if words[0] == "its" && relation_possessive(&words[1]) {
        return Some(RelatedHolderHead::ObjectRelation { relation: 1 });
    }
    if matches!(words[0].as_str(), "this" | "that" | "the")
        && (words[1].ends_with("'s") || words[1].ends_with("\u{2019}s"))
        && relation_possessive(&words[2])
    {
        return Some(RelatedHolderHead::ObjectRelation { relation: 2 });
    }
    None
}

/// The relation word a possessive relation holder restates.
fn relation_word(raw: &str) -> &'static str {
    if is_possessive_of(&raw.to_ascii_lowercase(), "owner") {
        "owner"
    } else {
        "controller"
    }
}

/// A related zone holder (`that player's hand`, `their graveyard`, `its
/// controller's graveyard`, `defending player's hand`, `target opponent's
/// hand`) resolved by the one binding environment the enclosing program
/// installed. The possessive restates the player reference its readers
/// already own: `that player` (`recognize_that_player`), `defending player`,
/// `its controller` / `that NOUN's owner` (`recognize_bound_player_reference`)
/// and the distributive `they` of an action's own player
/// (`BindingEnvironment::acting_player`). `target PLAYER's` declares a player
/// target of the action reading the query, as `target opponent controls`
/// does. Only an action of an effect program resolves such a holder: a
/// static or cost count reads `your` or every player's zone, and a holder
/// read elsewhere fails here rather than counting another player's cards.
/// `None` (nothing read) when no related holder starts at the cursor.
fn recognize_related_zone_holder(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<MachineResult<super::RelatedPlayer>> {
    let head = related_holder_head(cursor)?;
    Some(read_related_zone_holder(cursor, head))
}

fn read_related_zone_holder(
    cursor: &mut OracleTokenCursor<'_>,
    head: RelatedHolderHead,
) -> MachineResult<super::RelatedPlayer> {
    cursor.enter("query.zone.holder.related");
    let environment = super::installed_binding_environment(cursor);
    if head == RelatedHolderHead::ChosenPlayer {
        cursor.enter("query.zone.holder.chosen-player");
        let reference = super::recognize_chosen_player(cursor, &environment)?;
        cursor.enter("query.zone.holder.related.lowering");
        cursor.require(
            related_holder_lowerable(reference),
            "a chosen player the program or the source resolves",
        )?;
        return Ok(super::RelatedPlayer::Bound(reference));
    }
    let Some(effect_index) = environment.effect_index else {
        return Err(cursor.fail(
            "an action of an effect program that resolves the zone's holder; outside one, only `your` or every player's zone is read",
        ));
    };
    let start = cursor.position();
    let reference = match head {
        RelatedHolderHead::DeclaredTarget { opponent } => {
            cursor.enter("query.zone.holder.declared-player");
            cursor.consume("target")?;
            cursor.advance_to(cursor.position() + 1)?;
            return Ok(super::RelatedPlayer::DeclaredTarget {
                binding: super::PlayerBinding(effect_index),
                opponent,
                site: start,
            });
        }
        RelatedHolderHead::Their => {
            cursor.enter("query.zone.holder.their");
            // The distributive `they` of the action being read names its
            // own player (`each player draws a card for each creature card
            // in their graveyard`); otherwise the pronoun names the one
            // player the program declared (`Target player draws X cards,
            // where X is the number of cards in their graveyard`) or, when
            // the program declares none, the player the triggering event
            // records: the shared player-anaphor resolution that `they
            // control` reads.
            let reference = match resolve_player_anaphor(&environment) {
                PlayerAnaphorAntecedent::ActingPlayer => super::BoundPlayerReference::ActingPlayer,
                PlayerAnaphorAntecedent::EventPlayer => super::BoundPlayerReference::EventPlayer,
                PlayerAnaphorAntecedent::Declared(reference) => reference,
                PlayerAnaphorAntecedent::Ambiguous => {
                    return Err(cursor.fail(AMBIGUOUS_PLAYER_ANAPHOR));
                }
                PlayerAnaphorAntecedent::Absent => {
                    return Err(cursor.fail(
                        "a player `their` names: the player of the action being read, the player the program declared or the event's player",
                    ));
                }
            };
            cursor.consume("their")?;
            reference
        }
        RelatedHolderHead::ThatPlayer
        | RelatedHolderHead::DefendingPlayer
        | RelatedHolderHead::ChosenPlayer
        | RelatedHolderHead::ObjectRelation { .. } => {
            let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
            let (offset, word) = match head {
                RelatedHolderHead::ObjectRelation { relation } => {
                    let raw = cursor.peek_ahead(relation).unwrap_or("").to_string();
                    (relation, relation_word(&raw))
                }
                _ => (1, "player"),
            };
            reclassify_token(&mut tokens, start + offset, word);
            let mut view = cursor.with_tokens(&tokens);
            let reference = match head {
                RelatedHolderHead::ThatPlayer => {
                    view.enter("query.zone.holder.that-player");
                    super::recognize_that_player(&mut view, &environment)?
                }
                RelatedHolderHead::DefendingPlayer => {
                    view.enter("query.zone.holder.defending-player");
                    super::recognize_defending_player(
                        &mut view,
                        environment.frame.defending_player,
                    )?
                }
                _ => {
                    view.enter("query.zone.holder.object-relation");
                    view.require(
                        super::object_related_player_head_length(&view) == Some(offset + 1),
                        "`its controller's`, `that NOUN's owner's` or `this NOUN's controller's`",
                    )?;
                    super::recognize_bound_player_reference(&mut view, &environment)?
                }
            };
            cursor.advance_to(view.position())?;
            reference
        }
    };
    cursor.enter("query.zone.holder.related.lowering");
    cursor.require(
        related_holder_lowerable(reference),
        "a holder the program resolves: a declared or event player, the action's own player, or the player of a bound object",
    )?;
    Ok(super::RelatedPlayer::Bound(reference))
}

/// The player a plural pronoun (`they`, `their`) or a role anaphor (`that
/// opponent`) stands for, read from the binding environment's registry of
/// player antecedents (CR 608.2c). The resolution never mints a player: it
/// names the nearest antecedent only when exactly one kind of antecedent is
/// available, and otherwise says which reading failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerAnaphorAntecedent {
    /// The player of the action whose operand is read: each member of the
    /// population the action's player slot names, in turn (`each player
    /// loses 1 life for each creature they control`, `for each opponent,
    /// ... that opponent controls`).
    ActingPlayer,
    /// The player the triggering event records, when the program declares
    /// no player of its own.
    EventPlayer,
    /// The one player an earlier action of the program declared (`Target
    /// player draws X cards ... they control`, `that player`).
    Declared(super::BoundPlayerReference),
    /// Two kinds of antecedent qualify at once: a declared player and the
    /// event's player or a declared player set. The pronoun is refused
    /// rather than resolved by guessing.
    Ambiguous,
    /// No antecedent: the parent's own reading and diagnostic stand.
    Absent,
}

/// The diagnostic of an ambiguous player anaphor.
pub(in crate::oracle::canonical) const AMBIGUOUS_PLAYER_ANAPHOR: &str = "one unambiguous player antecedent: a declared player and the event's player or a declared player set both qualify";

/// Resolves a player anaphor against `environment`. The acting player of an
/// iteration or distributive action is the nearest antecedent. Without it, a
/// declared player (the latest declaration wins, as `that player` reads it)
/// is the antecedent unless the event's player or a declared player set also
/// qualifies. A declared target that also admits permanents (`target player
/// or planeswalker`) is named only by the disjunction `that player or that
/// NOUN's controller` and no pronoun resolves it.
pub(in crate::oracle::canonical) fn resolve_player_anaphor(
    environment: &super::BindingEnvironment,
) -> PlayerAnaphorAntecedent {
    if environment.acting_player {
        return PlayerAnaphorAntecedent::ActingPlayer;
    }
    if let Some(player) = environment.sentence_player {
        return PlayerAnaphorAntecedent::Declared(player);
    }
    if environment.player.is_none() && environment.player_target.is_none() {
        return if environment.frame.event_player {
            PlayerAnaphorAntecedent::EventPlayer
        } else {
            PlayerAnaphorAntecedent::Absent
        };
    }
    let target = environment.player_target.as_ref().filter(|target| {
        environment
            .player
            .is_none_or(|player| target.binding.effect_index > player.0)
    });
    let declared = match target {
        Some(target) => matches!(target.selector, super::TargetSelector::Player(_)).then_some(
            super::BoundPlayerReference::ObjectRelation {
                relation: super::ObjectPlayerRelation::Controller,
                object: super::PermanentEffectReference::Target(target.binding),
            },
        ),
        None => environment.player.map(super::BoundPlayerReference::Bound),
    };
    match declared {
        None => PlayerAnaphorAntecedent::Absent,
        Some(_) if environment.frame.event_player || environment.players.is_some() => {
            PlayerAnaphorAntecedent::Ambiguous
        }
        Some(reference) => PlayerAnaphorAntecedent::Declared(reference),
    }
}

/// The bound players a zone holder lowers (`effects::lower_zone_holder_player`):
/// an earlier player declaration of the program, the controller or owner of a
/// declared target, or any reference with a context-free value.
fn related_holder_lowerable(reference: super::BoundPlayerReference) -> bool {
    match reference {
        super::BoundPlayerReference::Bound(_)
        | super::BoundPlayerReference::ObjectRelation {
            object: super::PermanentEffectReference::Target(_),
            ..
        } => true,
        other => crate::oracle::canonical::effects::bound_player_reference_value(other, &[], &[])
            .is_some(),
    }
}

/// Which end of a measure a superlative player predicate selects (`the
/// most`, `the highest`; `the fewest`, `the lowest`, `the least`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerExtremum {
    Greatest,
    Least,
}

/// A relative predicate restricting a player population (CR 102.1-102.3):
/// the same player-state propositions the condition grammar reads
/// (`player_condition.rs`), here about each member in turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerRelativePredicate {
    /// `who controls N QUERY`, `who has N life`, `with exactly 13 life`,
    /// `who doesn't control QUERY` (`negated`).
    State {
        proposition: super::PlayerStateProposition,
        negated: bool,
    },
    /// `who controls the most|fewest QUERY`, `with the most|least life`,
    /// `with the highest|lowest life total`: every member whose measure
    /// is the extremum of the population, ties included.
    Superlative {
        measure: super::PlayerStateMeasure,
        extremum: PlayerExtremum,
    },
    /// `who lost life this turn`, `who was dealt combat damage this turn`:
    /// an event of this turn whose player is the member.
    History(MemberHistory),
    /// `who does`, `who doesn't`, `who didn't`, `who can't` (CR 608.2c):
    /// the member performed (`performed`) or did not perform the instruction
    /// of the immediately preceding population action of the program at
    /// `producer`, which every member of this population was given. The
    /// runtime records each member's measured performance of that action.
    Performance { producer: usize, performed: bool },
    /// `who discarded a card this way`, `who didn't discard a nonland card
    /// this way`, `who drew two or more cards this way` (CR 608.2c): the
    /// objects the member's own performance of the immediately preceding
    /// population action affected, restated by the same verb and counted
    /// against a threshold. The runtime records each member's count while
    /// the producer's player loop runs.
    ActionResult(MemberActionResult),
    /// `who controls more lands than you`, `who has at least two more cards
    /// in hand than you do`, `with more life than you` (CR 102.1): one
    /// measure of the member compared with the same measure of the ability's
    /// controller, read when the restriction is evaluated.
    ComparedWithController(super::ControllerComparison),
    /// `being attacked`, `who is|are being attacked` (CR 506.2, 508.1b): a
    /// creature attacks the member in the current combat.
    BeingAttacked,
}

impl PlayerRelativePredicate {
    /// Whether the predicate is about the member alone (or the member and
    /// the ability controller), so that it can restrict any player the
    /// reader names: a declared target candidate, a population member. A
    /// superlative compares the member with the whole population and a
    /// performance restates an earlier action; neither is such a predicate.
    pub(in crate::oracle::canonical) fn is_member_predicate(&self) -> bool {
        matches!(
            self,
            Self::State { .. }
                | Self::History(_)
                | Self::ComparedWithController(_)
                | Self::BeingAttacked
        )
    }
}

/// The restated result of one member's performance of the preceding
/// population action (`who didn't discard a nonland card this way`): the
/// producer's effect index, the restated objects (the shared action-result
/// reference: verb and noun), the count those objects must reach, and
/// whether the relative is negated. A member satisfies the relative when
/// its count meets `threshold`, or fails it when `negated`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct MemberActionResult {
    pub producer: usize,
    pub reference: super::ActionResultReferenceNode,
    pub threshold: super::CountThreshold,
    pub negated: bool,
}

/// An event of this turn a population member took part in (CR 119.3 life
/// loss, CR 120.3 damage dealt to a player).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum MemberHistory {
    LostLife,
    DealtDamage {
        combat_only: bool,
        /// `by SOURCE` (CR 120.2): only damage the ability's source dealt.
        by_source: bool,
    },
    /// `attacked [with a creature] this turn` (CR 508.1, 506.3): the member
    /// was the active player who declared at least one attacking creature
    /// this turn. Only creatures attack, so the `with a creature` restatement
    /// is the same event; a defender restriction (`attacked you`) is not
    /// read here.
    Attacked,
}

/// A player population restricted by an exclusion and/or a relative
/// predicate (`each player other than its controller`, `each opponent who
/// doesn't control an Elf`, `each player who controls the most lands`).
/// The population, the excluded player and the predicate are independent
/// typed parts; the performer slot, a count or a recipient consume the same
/// node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerPopulationQueryNode {
    pub players: PlayerSetReferenceNode,
    /// `each other player`: the population minus the ability controller.
    pub excluding_controller: bool,
    /// `other than PLAYER`: one bound player removed from the population.
    pub except: Option<super::PlayerEffectSubject>,
    pub predicate: Option<PlayerRelativePredicate>,
    /// `the player who controls the most creatures`, `the player with the
    /// most life`: a definite description names one player. Only a sole
    /// member holding the extremum is that player; on a tie no player is
    /// (an `or tied` restatement would include the tied players and is not
    /// this description).
    pub unique: bool,
}

/// True when a relative restriction of a player population starts at the
/// cursor (`who`, `whose`, `with`, `other than`). Lexical lookahead only.
pub(in crate::oracle::canonical) fn player_relative_clause_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "who")
        || word_at(cursor, 0, "whose")
        || word_at(cursor, 0, "with")
        || that_relative_starts(cursor)
        || being_attacked_starts(cursor)
        || (word_at(cursor, 0, "other") && word_at(cursor, 1, "than"))
}

/// `that` as the subject relative pronoun of a player noun (`opponents that
/// were dealt combat damage this turn`): the same clause as `who`. Only a
/// verb the `who` clause reads follows it, so a demonstrative `that NOUN`
/// after a player phrase never opens a restriction. Lexical lookahead.
fn that_relative_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "that")
        && ([
            "was", "were", "is", "are", "lost", "attacked", "controls", "control", "has", "have",
        ]
        .iter()
        .any(|verb| word_at(cursor, 1, verb))
            || super::past_cast_verb_at(cursor, 1).is_some())
}

/// The participial restriction `being attacked` after a player noun
/// (`each opponent being attacked`). Lexical lookahead.
fn being_attacked_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "being") && word_at(cursor, 1, "attacked")
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The bindings a population exclusion may name (`other than its
/// controller`, `other than that player`).
#[derive(Clone, Debug, Default)]
pub(in crate::oracle::canonical) struct PlayerRelativeContext {
    pub player_antecedent: Option<super::PlayerBinding>,
    pub event_player: bool,
    pub object_antecedent: Option<super::ObjectSubjectAntecedent>,
    /// The immediately preceding population action of the program, whose
    /// per-member performance `who does` / `who didn't` observes.
    pub performance_producer: Option<super::PopulationPerformanceProducer>,
}

/// Reads the restriction of `population` at the cursor: an optional
/// `other than PLAYER`, then an optional relative predicate (`who ...`,
/// `with ...`). A restriction this grammar does not type fails with its
/// own state (`player-set.relative.*`), never as an unrestricted population.
pub(in crate::oracle::canonical) fn recognize_player_population_restriction(
    cursor: &mut OracleTokenCursor<'_>,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
    context: &PlayerRelativeContext,
) -> MachineResult<PlayerPopulationQueryNode> {
    recognize_player_population_restriction_in_number(
        cursor,
        players,
        excluding_controller,
        context,
        false,
    )
}

/// The same restriction after a plural population noun (`opponents who
/// control an artifact`): the relative verb agrees in the plural.
pub(in crate::oracle::canonical) fn recognize_player_population_restriction_in_number(
    cursor: &mut OracleTokenCursor<'_>,
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
    context: &PlayerRelativeContext,
    plural: bool,
) -> MachineResult<PlayerPopulationQueryNode> {
    let mut except = None;
    if word_at(cursor, 0, "other") && word_at(cursor, 1, "than") {
        cursor.enter("player-set.relative.exclusion");
        cursor.require(
            !excluding_controller,
            "one exclusion of a player population (`each other player` already excludes you)",
        )?;
        cursor.consume_phrase(&["other", "than"])?;
        except = Some(recognize_excluded_player(cursor, context)?);
    }
    let predicate = if word_at(cursor, 0, "who")
        || word_at(cursor, 0, "whose")
        || word_at(cursor, 0, "with")
        || that_relative_starts(cursor)
        || being_attacked_starts(cursor)
    {
        Some(recognize_player_relative_predicate(
            cursor,
            PopulationRestriction {
                players,
                excluding_controller,
                restricted: excluding_controller || except.is_some(),
                plural,
            },
            context,
        )?)
    } else {
        None
    };
    cursor.enter("player-set.relative.complete");
    cursor.require(
        except.is_some() || predicate.is_some(),
        "an exclusion or a relative predicate of the player population",
    )?;
    Ok(PlayerPopulationQueryNode {
        players,
        excluding_controller,
        except,
        predicate,
        unique: false,
    })
}

/// True when `the player who|with ...` starts at the cursor: a definite
/// description of one player by a relative predicate. Lexical lookahead.
pub(in crate::oracle::canonical) fn definite_player_description_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "the")
        && word_at(cursor, 1, "player")
        && (word_at(cursor, 2, "who") || word_at(cursor, 2, "with"))
}

/// `the player who controls the most QUERY`, `the player with the most
/// life`, `the player who has the highest life total`: the shared
/// superlative over every player (`recognize_player_population_restriction`)
/// read as one player (`unique`). A description by any other predicate
/// (`the player who lost life this turn`) does not single out one player
/// and fails explicitly; so does `or tied`, which names several players.
pub(in crate::oracle::canonical) fn recognize_definite_player_description(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PlayerRelativeContext,
) -> MachineResult<PlayerPopulationQueryNode> {
    cursor.enter("player-set.definite-description");
    cursor.consume_phrase(&["the", "player"])?;
    let mut query = recognize_player_population_restriction(
        cursor,
        PlayerSetReferenceNode::EachPlayer,
        false,
        context,
    )?;
    cursor.enter("player-set.definite-description.superlative");
    cursor.require(
        matches!(
            query.predicate,
            Some(PlayerRelativePredicate::Superlative { .. })
        ) && query.except.is_none(),
        "a superlative that singles out one player (`the player with the most life`)",
    )?;
    cursor.require(
        !super::superlative_tie_starts(cursor, None),
        "one player; `or tied` names every tied player and is not a definite description",
    )?;
    query.unique = true;
    Ok(query)
}

/// `other than its controller|owner`, `other than that player`: one player
/// the binding environment already names (CR 109.4, 108.3). A declared
/// target (`other than target player`) would open a declaration inside the
/// population and is refused explicitly.
fn recognize_excluded_player(
    cursor: &mut OracleTokenCursor<'_>,
    context: &PlayerRelativeContext,
) -> MachineResult<super::PlayerEffectSubject> {
    use super::source_sacrifice::atomic_action::player_subject::{
        player_anaphor_at, recognize_object_related_player_subject, recognize_player_effect_subject,
    };
    cursor.enter("player-set.relative.exclusion.player");
    if super::object_related_player_head_length(cursor).is_some() {
        return recognize_object_related_player_subject(cursor, context.object_antecedent.clone());
    }
    if player_anaphor_at(cursor).is_some() {
        return recognize_player_effect_subject(
            cursor,
            super::PlayerBinding(usize::MAX),
            context.player_antecedent,
            context.event_player,
        );
    }
    Err(cursor.fail(
        "a bound player after `other than` (`its controller`, `that player`); a declared target is not read here",
    ))
}

/// The population a relative predicate restricts, as read so far.
#[derive(Clone, Copy)]
struct PopulationRestriction {
    players: PlayerSetReferenceNode,
    excluding_controller: bool,
    /// An exclusion was read before the predicate.
    restricted: bool,
    /// The member noun is plural (`opponents who control`).
    plural: bool,
}

/// `who controls|has ...`, `who doesn't control ...`, `with ...`. The
/// proposition is the shared player-state grammar about the member; a
/// superlative compares the member with the whole population, so it is
/// read only for the unrestricted `each player` population.
fn recognize_player_relative_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    population: PopulationRestriction,
    context: &PlayerRelativeContext,
) -> MachineResult<PlayerRelativePredicate> {
    let PopulationRestriction {
        players,
        restricted,
        plural,
        ..
    } = population;
    // The member is a third-person player: its zones are `their` zones.
    let member = super::ConditionPlayerSubject::Quantified {
        quantifier: super::PlayerQuantifier::Every,
        population: super::PlayerPopulation::Players,
    };
    if word_at(cursor, 0, "whose") {
        cursor.consume("whose")?;
        cursor.enter("player-set.relative.whose");
        return Err(cursor.fail(
            "a player predicate this grammar types; a possessive `whose` predicate is not read",
        ));
    }
    if word_at(cursor, 0, "with") {
        cursor.enter("player-set.relative.with");
        cursor.consume("with")?;
        if super::controller_comparison_body_starts(cursor, 0) {
            // `opponents with more life than you`: a possession compared
            // with the ability controller's.
            cursor.enter("player-set.relative.with.comparison");
            return super::recognize_controller_comparison_body(cursor, true)
                .map(PlayerRelativePredicate::ComparedWithController);
        }
        if superlative_starts(cursor) {
            return recognize_superlative(
                cursor,
                players,
                restricted,
                SuperlativeFrame::Possession,
            );
        }
        cursor.enter("player-set.relative.with.proposition");
        return super::recognize_player_possession_proposition(cursor, member).map(|proposition| {
            PlayerRelativePredicate::State {
                proposition,
                negated: false,
            }
        });
    }
    if being_attacked_starts(cursor) {
        cursor.enter("player-set.relative.being-attacked");
        cursor.consume_phrase(&["being", "attacked"])?;
        return Ok(PlayerRelativePredicate::BeingAttacked);
    }
    cursor.enter("player-set.relative.who");
    // `that` after a player noun is the same subject relative pronoun.
    let pronoun = if that_relative_starts(cursor) {
        "that"
    } else {
        "who"
    };
    cursor.consume(pronoun)?;
    if (word_at(cursor, 0, "is") || word_at(cursor, 0, "are"))
        && word_at(cursor, 1, "being")
        && word_at(cursor, 2, "attacked")
    {
        cursor.enter("player-set.relative.who.being-attacked");
        cursor.require(
            word_at(cursor, 0, if plural { "are" } else { "is" }),
            "`is` after a singular member, `are` after a plural one",
        )?;
        let copula = cursor.peek().expect("checked copula").to_string();
        cursor.consume(&copula)?;
        cursor.consume_phrase(&["being", "attacked"])?;
        return Ok(PlayerRelativePredicate::BeingAttacked);
    }
    if let Some((elided, width)) = elliptical_performance_at(cursor, plural) {
        return recognize_performance_relative(cursor, population, context, elided, width);
    }
    if let Some(written) = written_performance_at(cursor, plural) {
        return recognize_written_performance(cursor, population, context, written);
    }
    if super::past_cast_verb_at(cursor, 0).is_some() {
        // `each opponent who cast a spell this turn`, `who didn't cast a
        // creature spell this turn` (CR 601.2i): the simple past is the same
        // for a singular and a plural member; the shared cast-history
        // proposition reads the count and its negation.
        cursor.enter("player-set.relative.who.cast");
        return super::recognize_past_cast_proposition(cursor).map(|proposition| {
            PlayerRelativePredicate::State {
                proposition,
                negated: false,
            }
        });
    }
    let negated = if word_at(cursor, 0, "doesn't") || word_at(cursor, 0, "don't") {
        let raw = cursor.peek().expect("checked negation").to_string();
        cursor.consume(&raw)?;
        true
    } else if word_at(cursor, 0, "does") && word_at(cursor, 1, "not") {
        cursor.consume_phrase(&["does", "not"])?;
        true
    } else {
        false
    };
    if !negated && let Some(history) = recognize_member_history(cursor, plural)? {
        return Ok(PlayerRelativePredicate::History(history));
    }
    if !negated && super::controller_comparison_starts(cursor, 0) {
        // `who controls more lands than you`, `who has at least two more
        // cards in hand than you do`: the verb agrees with the member noun.
        cursor.enter("player-set.relative.who.comparison");
        let agreeing = if plural {
            word_at(cursor, 0, "control") || word_at(cursor, 0, "have")
        } else {
            word_at(cursor, 0, "controls") || word_at(cursor, 0, "has")
        };
        cursor.require(
            agreeing,
            "a relative verb that agrees in number with the player noun",
        )?;
        return super::recognize_controller_comparison(cursor)
            .map(PlayerRelativePredicate::ComparedWithController);
    }
    cursor.enter("player-set.relative.who.verb");
    // `who doesn't control`, `opponents who control`: the base form after
    // a negation or a plural member; the third person otherwise.
    let (controls, has) = if negated || plural {
        ("control", "have")
    } else {
        ("controls", "has")
    };
    let possession = word_at(cursor, 0, has);
    if !possession && !word_at(cursor, 0, controls) {
        let found = cursor.peek().unwrap_or("").to_string();
        return Err(cursor.fail(&format!(
            "a player predicate this grammar types (`who controls`, `who has`, `who doesn't control`); `who {found}` is not read"
        )));
    }
    let raw = cursor.peek().expect("checked verb").to_string();
    cursor.consume(&raw)?;
    if possession {
        if !negated && superlative_starts(cursor) {
            return recognize_superlative(
                cursor,
                players,
                restricted,
                SuperlativeFrame::Possession,
            );
        }
        cursor.enter("player-set.relative.who.has");
        return super::recognize_player_possession_proposition(cursor, member).map(|proposition| {
            PlayerRelativePredicate::State {
                proposition,
                negated,
            }
        });
    }
    if !negated && superlative_starts(cursor) {
        return recognize_superlative(cursor, players, restricted, SuperlativeFrame::Controls);
    }
    cursor.enter("player-set.relative.who.controls");
    super::recognize_controlled_permanents_proposition(cursor).map(|proposition| {
        PlayerRelativePredicate::State {
            proposition,
            negated,
        }
    })
}

/// The elided outcome of a relative whose verb phrase restates the
/// preceding instruction by ellipsis (CR 608.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ElidedPerformance {
    /// `who does`, `who did`.
    Did,
    /// `who doesn't`, `who didn't`, `who does not`, `who did not`.
    DidNot,
    /// `who can't`, `who cannot`: the member could not perform a mandatory
    /// instruction.
    CouldNot,
}

/// `does|did|doesn't|didn't|does not|did not|can't|cannot` after `who`,
/// followed directly by the finite verb (or modal) of the main clause: the
/// relative's verb phrase is elided (`each player who does draws seven
/// cards`, `each opponent who can't loses 3 life`). A verb phrase written
/// out (`who doesn't control an Elf`, `who didn't discard a card this way`)
/// is not an ellipsis and stays with the proposition grammar. Only a
/// singular member is read: after a plural noun the main verb's base form
/// cannot be told from a written-out relative verb. Lexical lookahead.
fn elliptical_performance_at(
    cursor: &OracleTokenCursor<'_>,
    plural: bool,
) -> Option<(ElidedPerformance, usize)> {
    let words = holder_words(cursor, 2);
    let auxiliary = words[0].replace('\u{2019}', "'");
    let (performance, width) = match (auxiliary.as_str(), words[1].as_str()) {
        ("does" | "did" | "do", "not") => (ElidedPerformance::DidNot, 2),
        ("does" | "did" | "do", _) => (ElidedPerformance::Did, 1),
        ("doesn't" | "didn't" | "don't", _) => (ElidedPerformance::DidNot, 1),
        ("can't" | "cannot", _) => (ElidedPerformance::CouldNot, 1),
        _ => return None,
    };
    // The relative closes its noun phrase (`for each opponent who does,
    // ...`, `deals 3 damage to each opponent who didn't.`): nothing of the
    // relative follows the auxiliary, for a singular or a plural member.
    if cursor
        .peek_ahead(width)
        .is_none_or(|next| matches!(next, "," | "." | ";"))
    {
        return Some((performance, width));
    }
    // Before a main verb only a singular member is read: after a plural
    // noun the main verb's base form cannot be told from a written-out
    // relative verb (`do` and `don't` agree only with a plural member).
    if plural || matches!(auxiliary.as_str(), "do" | "don't") {
        return None;
    }
    let main = cursor.peek_ahead(width)?;
    let finite = super::lookup_auxiliary(main).is_some()
        || super::lookup_verb(main, &super::ALL_LEMMAS).is_some_and(|(_, forms)| {
            forms.contains(&super::VerbForm::ThirdPersonSingular)
                && !forms.contains(&super::VerbForm::Base)
        });
    finite.then_some((performance, width))
}

/// The elided relative of a population whose members were all given the
/// immediately preceding population action of the program (the context's
/// performance producer, CR 608.2c): `who does` keeps the members who
/// performed its instruction, `who doesn't` / `who didn't` those who did
/// not, and `who can't` those who could not perform a mandatory one. The
/// performance is the engine's measured one (an instruction partly done is
/// not performed, CR 609.3). Without such a producer the ellipsis restates
/// nothing and fails here; a member outside the producer's population was
/// never given the instruction and is refused too.
fn recognize_performance_relative(
    cursor: &mut OracleTokenCursor<'_>,
    population: PopulationRestriction,
    context: &PlayerRelativeContext,
    elided: ElidedPerformance,
    width: usize,
) -> MachineResult<PlayerRelativePredicate> {
    cursor.enter("player-set.relative.who.performance");
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("player-set.relative.who.performance.producer");
    let producer = cursor.require_value(
        context.performance_producer,
        "an immediately preceding instruction of each player of a population that `who does` / `who didn't` restates",
    )?;
    cursor.require(
        super::population_observed_by_producer(
            &producer,
            population.players,
            population.excluding_controller,
            elided == ElidedPerformance::Did,
        ),
        "a population whose every member was given the preceding instruction",
    )?;
    cursor.enter("player-set.relative.who.performance.permission");
    cursor.require(
        !(elided == ElidedPerformance::CouldNot && producer.optional),
        "`who can't` after a mandatory instruction; a permission's outcome is `who doesn't`",
    )?;
    Ok(PlayerRelativePredicate::Performance {
        producer: producer.effect_index,
        performed: elided == ElidedPerformance::Did,
    })
}

/// The verb of a written-out restatement of the preceding population
/// action, read from the shared verb lexicon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestatedVerb {
    /// A verb whose action records the objects it affected (`discard`,
    /// `draw`, `sacrifice`, `mill`, `exile`, `reveal`, `tap`, `return`):
    /// the relative counts the member's own restated objects.
    Result(super::ActionResultVerb),
    /// `search a|their library` (CR 701.23): a search records no object a
    /// count could read; the relative observes the member's performance.
    SearchLibrary,
}

/// The restated action verb of a lexicon lemma, if the lemma names one.
fn restated_verb(lemma: super::VerbLemma) -> Option<RestatedVerb> {
    use super::{ActionResultVerb as Result, VerbLemma as Lemma};
    Some(RestatedVerb::Result(match lemma {
        Lemma::Discard => Result::Discarded,
        Lemma::Draw => Result::Drawn,
        Lemma::Sacrifice => Result::Sacrificed,
        Lemma::Mill => Result::Milled,
        Lemma::Exile => Result::Exiled,
        Lemma::Reveal => Result::Revealed,
        Lemma::Tap => Result::Tapped,
        Lemma::Return => Result::Returned,
        Lemma::Search => return Some(RestatedVerb::SearchLibrary),
        _ => return None,
    }))
}

/// A written-out relative restating the preceding population action at the
/// cursor (after `who`): its negation width, its verb, and the offset of
/// `this way` that closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WrittenPerformance {
    negation: usize,
    verb: RestatedVerb,
    this_way: usize,
}

/// `[didn't|did not|doesn't|does not|don't|do not] VERB OBJECTS this way`
/// after `who` (CR 608.2c): the relative restates the instruction the
/// preceding population action gave each member, by the same verb. A
/// negated verb takes the base form; otherwise the simple past, or the
/// present that agrees with the member noun (`who searches a library this
/// way`). Without `this way` before the clause ends the relative restates
/// no action and the proposition grammar keeps the phrase. Lexical
/// lookahead only.
fn written_performance_at(
    cursor: &OracleTokenCursor<'_>,
    plural: bool,
) -> Option<WrittenPerformance> {
    let words = holder_words(cursor, 2);
    let first = words[0].replace('\u{2019}', "'");
    let negation = match (first.as_str(), words[1].as_str()) {
        ("did" | "does" | "do", "not") => 2,
        ("didn't" | "doesn't" | "don't", _) => 1,
        _ => 0,
    };
    let raw = cursor.peek_ahead(negation)?;
    let (entry, forms) = super::lookup_verb(raw, &super::ALL_LEMMAS)?;
    let verb = restated_verb(entry.lemma)?;
    let agrees = if negation > 0 {
        forms.contains(&super::VerbForm::Base)
    } else {
        forms.contains(&super::VerbForm::Past)
            || forms.contains(if plural {
                &super::VerbForm::Base
            } else {
                &super::VerbForm::ThirdPersonSingular
            })
    };
    if !agrees {
        return None;
    }
    let this_way = (negation + 1..negation + 16)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| word_at(cursor, *offset, "this") && word_at(cursor, offset + 1, "way"))?;
    Some(WrittenPerformance {
        negation,
        verb,
        this_way,
    })
}

/// `who discarded a card this way`, `who didn't discard a nonland card this
/// way`, `who drew two or more cards this way`, `who searched their library
/// this way` (CR 608.2c): the written-out restatement of the instruction
/// the immediately preceding population action (the context's performance
/// producer) gave each member. The restated objects are the shared object
/// query bounded before `this way`, counted on what the member's own
/// performance affected; a search, which records no object, restates the
/// member's performance itself. A negated relative needs every member of
/// the population to have been given the instruction. Without a producer
/// the restatement names no action and fails here; a producer that is not
/// the restated verb's action fails when the program is lowered.
fn recognize_written_performance(
    cursor: &mut OracleTokenCursor<'_>,
    population: PopulationRestriction,
    context: &PlayerRelativeContext,
    written: WrittenPerformance,
) -> MachineResult<PlayerRelativePredicate> {
    cursor.enter("player-set.relative.who.this-way");
    let negated = written.negation > 0;
    let start = cursor.position();
    cursor.advance_to(start + written.negation + 1)?;
    cursor.enter("player-set.relative.who.this-way.producer");
    let producer = cursor.require_value(
        context.performance_producer,
        "an immediately preceding instruction of each player of a population that the relative restates `this way`",
    )?;
    cursor.require(
        super::population_observed_by_producer(
            &producer,
            population.players,
            population.excluding_controller,
            !negated,
        ),
        "a population whose every member was given the preceding instruction",
    )?;
    let end = start + written.this_way;
    let predicate = match written.verb {
        RestatedVerb::SearchLibrary => {
            cursor.enter("player-set.relative.who.this-way.searched-library");
            cursor.require(
                producer.searches_library,
                "a preceding instruction that searches each member's library",
            )?;
            cursor.require(
                word_at(cursor, 0, "their") || word_at(cursor, 0, "a"),
                "`their library` or `a library` after `searched`",
            )?;
            cursor.advance_to(cursor.position() + 1)?;
            cursor.consume("library")?;
            PlayerRelativePredicate::Performance {
                producer: producer.effect_index,
                performed: !negated,
            }
        }
        RestatedVerb::Result(verb) => {
            cursor.enter("player-set.relative.who.this-way.objects");
            let threshold = recognize_restated_count(cursor)?;
            let query = cursor.bounded(end, super::recognize_object_query)?;
            cursor.enter("player-set.relative.who.this-way.query");
            cursor.require(
                query.controller.is_none() && query.predicate.has_nominal_head(),
                "a nominal object phrase without a controller relation",
            )?;
            let domain = if verb.preserves_card_characteristics() {
                super::ObjectKind::Card
            } else {
                super::ObjectKind::Permanent
            };
            cursor.require(
                query.predicate.is_in_domain(domain),
                "objects of the kind the restated action affects (cards, or permanents)",
            )?;
            PlayerRelativePredicate::ActionResult(MemberActionResult {
                producer: producer.effect_index,
                reference: super::ActionResultReferenceNode::new(query.predicate, verb),
                threshold,
                negated,
            })
        }
    };
    cursor.enter("player-set.relative.who.this-way.end");
    cursor.require(
        cursor.position() == end,
        "the restated objects ending at `this way`",
    )?;
    cursor.consume_phrase(&["this", "way"])?;
    Ok(predicate)
}

/// The count of a restated object phrase: `a`/`an`/`one` (at least one), a
/// bare cardinal (`two nonland cards`: at least two), or the shared count
/// threshold (`two or more`, `at least two`, `exactly one`).
fn recognize_restated_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::CountThreshold> {
    let bare = cursor.peek().and_then(|raw| {
        raw.parse::<i64>()
            .ok()
            .or_else(|| super::super::parse_number_word(raw))
    });
    if let Some(value) = bare
        && !word_at(cursor, 1, "or")
    {
        cursor.require(value >= 1, "a positive count of restated objects")?;
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(super::CountThreshold::at_least(value));
    }
    super::recognize_count_threshold(cursor, true)
}

/// `lost life this turn`, `was|were dealt [combat] damage this turn`,
/// `attacked [with a creature] this turn` after `who`: the member's events
/// of this turn. `None` (nothing consumed) for
/// another verb, which the proposition grammar reads.
fn recognize_member_history(
    cursor: &mut OracleTokenCursor<'_>,
    plural: bool,
) -> MachineResult<Option<MemberHistory>> {
    let history = if word_at(cursor, 0, "lost") && word_at(cursor, 1, "life") {
        cursor.enter("player-set.relative.who.lost-life");
        cursor.consume_phrase(&["lost", "life"])?;
        MemberHistory::LostLife
    } else if (word_at(cursor, 0, "was") || word_at(cursor, 0, "were"))
        && word_at(cursor, 1, "dealt")
    {
        cursor.enter("player-set.relative.who.dealt-damage");
        cursor.require(
            word_at(cursor, 0, if plural { "were" } else { "was" }),
            "`was` after a singular member, `were` after a plural one",
        )?;
        let copula = cursor.peek().expect("checked copula").to_string();
        cursor.consume(&copula)?;
        cursor.consume("dealt")?;
        let combat_only = word_at(cursor, 0, "combat");
        if combat_only {
            cursor.consume("combat")?;
        }
        cursor.consume("damage")?;
        // `by this creature`, `by NAME`: the shared source reference, with
        // the name links the enclosing ability installed.
        let by_source = word_at(cursor, 0, "by");
        if by_source {
            cursor.enter("player-set.relative.who.dealt-damage.source");
            cursor.consume("by")?;
            let names = cursor.source_names().to_vec();
            super::recognize_source_reference(cursor, &names, None)?;
        }
        MemberHistory::DealtDamage {
            combat_only,
            by_source,
        }
    } else if word_at(cursor, 0, "attacked") {
        cursor.enter("player-set.relative.who.attacked");
        cursor.consume("attacked")?;
        // CR 506.2: a defender restriction (`attacked you`, `attacked you or
        // a planeswalker you control`) names the defending player of each
        // attack; it is not this unrestricted history.
        cursor.enter("player-set.relative.who.attacked.defender");
        cursor.require(
            !word_at(cursor, 0, "you"),
            "an attack history without a defender restriction",
        )?;
        if word_at(cursor, 0, "with") {
            cursor.enter("player-set.relative.who.attacked.attacker");
            cursor.consume("with")?;
            if word_at(cursor, 0, "a") {
                cursor.consume_phrase(&["a", "creature"])?;
            } else {
                cursor.consume_phrase(&["one", "or", "more", "creatures"])?;
            }
        }
        MemberHistory::Attacked
    } else {
        return Ok(None);
    };
    // CR 500: the events of this turn; another window is not read here.
    cursor.enter("player-set.relative.who.history-window");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(Some(history))
}

fn superlative_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "the")
        && ["most", "fewest", "least", "highest", "lowest", "greatest"]
            .iter()
            .any(|extremum| word_at(cursor, 1, extremum))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SuperlativeFrame {
    /// `controls the most QUERY`.
    Controls,
    /// `has|with the most life`, `the highest life total`.
    Possession,
}

/// `the most|fewest QUERY` after `controls`; `the most|least life`, `the
/// highest|lowest life total` after `has`/`with` (compared with every
/// player of the game, ties included).
fn recognize_superlative(
    cursor: &mut OracleTokenCursor<'_>,
    players: PlayerSetReferenceNode,
    restricted: bool,
    frame: SuperlativeFrame,
) -> MachineResult<PlayerRelativePredicate> {
    cursor.enter("player-set.relative.superlative");
    cursor.require(
        players == PlayerSetReferenceNode::EachPlayer && !restricted,
        "a superlative of every player (`each player who controls the most ...`)",
    )?;
    cursor.consume("the")?;
    let written = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| cursor.fail("`most`, `fewest`, `highest` or `lowest`"))?;
    let extremum = match written.as_str() {
        "most" | "highest" | "greatest" => PlayerExtremum::Greatest,
        "fewest" | "least" | "lowest" => PlayerExtremum::Least,
        _ => return Err(cursor.fail("`most`, `fewest`, `highest` or `lowest`")),
    };
    cursor.advance_to(cursor.position() + 1)?;
    let measure = match frame {
        SuperlativeFrame::Controls => {
            cursor.enter("player-set.relative.superlative.controls");
            cursor.require(
                written == "most" || written == "fewest",
                "`the most` or `the fewest` before a controlled-permanent query",
            )?;
            let query = super::recognize_object_query(cursor)?;
            cursor.require(
                query.controller.is_none(),
                "a permanent query without its own controller relation",
            )?;
            cursor.require(
                query
                    .predicate
                    .supports_domain(super::ObjectKind::Permanent),
                "a predicate valid for a battlefield permanent",
            )?;
            super::PlayerStateMeasure::ControlledPermanents {
                predicate: query.predicate,
                exclude_source: false,
            }
        }
        // `the most cards in hand`: the comparative possession measure the
        // `more cards in hand than each other player` condition reads.
        SuperlativeFrame::Possession if word_at(cursor, 0, "cards") => {
            cursor.enter("player-set.relative.superlative.cards");
            cursor.require(
                matches!(written.as_str(), "most" | "fewest"),
                "`the most|fewest cards in ZONE`",
            )?;
            super::recognize_comparative_possession(cursor)?
        }
        SuperlativeFrame::Possession => {
            cursor.enter("player-set.relative.superlative.life");
            cursor.consume("life")?;
            if matches!(written.as_str(), "highest" | "lowest" | "greatest") {
                cursor.consume("total")?;
            } else {
                cursor.require(
                    !word_at(cursor, 0, "total"),
                    "`the most life` or `the highest life total`",
                )?;
            }
            super::PlayerStateMeasure::Life
        }
    };
    // `or tied for the most ...` restates the ties the extremum includes;
    // it is not read here and fails at the parent's verb.
    cursor.enter("player-set.relative.superlative.complete");
    Ok(PlayerRelativePredicate::Superlative { measure, extremum })
}

/// True when the action's player slot names a player other than the
/// ability's controller, so a distributive `they` in its trailing operands
/// (`... for each creature they control`) names that player: a performed
/// action (its performer), each member of a player set, a declared or bound
/// player, or another player reference.
pub(in crate::oracle::canonical) fn names_acting_player(effect: &super::LocalEffectNode) -> bool {
    match effect {
        super::LocalEffectNode::Performed(_)
        | super::LocalEffectNode::QuantifiedPlayerAction(_)
        | super::LocalEffectNode::TargetPlayerLife(_) => true,
        super::LocalEffectNode::PlayerAction(action) => {
            action.player != super::PlayerEffectSubject::Controller
        }
        super::LocalEffectNode::GainLife(life) => {
            life.player != super::LocalPlayerReference::Controller
        }
        super::LocalEffectNode::LoseLife(life) => {
            life.player != super::LocalPlayerReference::Controller
        }
        _ => false,
    }
}

/// Reads an action's operands with its acting player installed (the shared
/// binding-environment slot, `player_subject::with_acting_player`).
pub(in crate::oracle::canonical) fn read_with_acting_player<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    super::source_sacrifice::atomic_action::player_subject::with_acting_player(cursor, read)
}
