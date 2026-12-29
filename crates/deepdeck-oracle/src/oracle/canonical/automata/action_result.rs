//! Result reuse of an earlier action: `OBJECTS VERBed this way` (CR 608.2c).
//!
//! The child owns only the restated noun phrase and the past-participle verb.
//! It never chooses the producing action: the program parent that owns the
//! earlier actions resolves the antecedent, and lowering binds that action's
//! affected objects under a compiler-assigned identifier. A verb without a
//! producing action of the same kind, or a noun the antecedent does not
//! guarantee, fails explicitly instead of counting zero.
//!
//! This module is the canonical home of the restated-result vocabulary: the
//! participle reader (`action_result_participle_at`), the noun phrase reader
//! (`recognize_action_result_reference`), the numeric readers (`the number of
//! OBJECTS VERBed this way`, `that many`, `that much`) and the antecedent
//! resolution every consumer (counts, conditions, iterations, aggregates)
//! shares. Another reader of `VERBed this way` calls these entry points.
//!
//! ```text
//! ActionResult := ObjectCollection Tail [Relative]
//! Tail         := [PastControl] Participle [Origin] "this" "way"
//!               | Performer ActivePast [Origin] "this" "way"
//!               | [PastControl'] "that" "died" "this" "way"
//! PastControl  := ResultPlayer "controlled" "that" ("was" | "were")
//! PastControl' := ResultPlayer "controlled"
//! Performer    := ResultPlayer                       (`cards they exiled`)
//! ResultPlayer := "you" | "they"
//! Origin       := "from" Holder ("hand" | "graveyard" | "library")  (exiled)
//! Participle   := Verb [Destination]
//!               | "put" "into" Holder ("graveyard" | "graveyards")
//!               | "put" "into" "exile"
//!               | "dealt" "damage"
//! Verb         := "destroyed" | "milled" | "discarded" | "revealed" | "drawn"
//!               | "exiled" | "sacrificed" | "tapped" | "returned"
//! Destination  := "to" OwnerHolder ("hand" | "hands")      (after returned)
//! Relative     := ("that's" | "that" "is" | "that" "are") [Article] ObjectQuery
//! Active       := "you" ActiveVerb Threshold ObjectCollection "this" "way"
//! ```
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CardZoneChangeAction, ConditionAtom, ConditionComparison, ConditionNumber,
    ConditionPlayerSubject, LocalEffectNode, ObjectKind, ObjectPredicate, PlayerActionNode,
    SacrificeEffectNode, SingularPlayerAction, ZoneChangeAction, recognize_count_threshold,
    recognize_object_collection, threshold_comparison,
};

/// The action whose affected objects a `VERBed this way` phrase restates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionResultVerb {
    /// Permanents put into a graveyard by a destroy action (CR 701.8).
    Destroyed,
    /// Cards put into a graveyard from a library by mill (CR 701.17).
    Milled,
    /// Cards put into a graveyard from a hand by discard (CR 701.9).
    Discarded,
    /// Cards revealed (CR 701.16): they stay where they are.
    Revealed,
    /// Target cards moved to exile from a card zone (CR 701.13a). They keep
    /// their characteristics there; a permanent exiled from the battlefield
    /// (a token ceases to exist) has no producer of this verb yet.
    Exiled,
    /// Permanents put into a graveyard by sacrifice (CR 701.21a).
    Sacrificed,
    /// Permanents that became tapped (CR 701.26a). They stay on the
    /// battlefield; only those the action actually tapped are recorded.
    Tapped,
    /// Permanents returned from the battlefield to their owners' hands
    /// (CR 400.7: each card is a new object in the hand).
    Returned,
    /// Permanents a damage action actually dealt damage to (CR 120.3;
    /// prevented damage is not dealt, CR 615.1). They stay on the
    /// battlefield while the program resolves; only the two-word participle
    /// `dealt damage` names them (`action_result_participle_at`).
    DealtDamage,
    /// Cards a draw action put into its player's hand (CR 121.1): `cards
    /// drawn this way`. The drawn cards keep their characteristics.
    Drawn,
    /// Cards a mill put into their owners' graveyards (CR 701.17, 400.3):
    /// `cards put into a graveyard this way`, `put into their graveyard`.
    /// The phrase restates the mill's own destination; it filters nothing.
    PutIntoGraveyard,
    /// `put into your graveyard this way`: the cards a mill of the ability
    /// controller's own library put into that player's graveyard. A
    /// library's cards are owned by its holder (CR 400.3), so only a mill by
    /// the controller restates this destination; any other producer fails
    /// at lowering instead of counting another player's cards.
    PutIntoYourGraveyard,
    /// `creatures that died this way` (CR 700.4): the permanents a destroy
    /// or a sacrifice removed that were put into a graveyard from the
    /// battlefield. A destruction an exile replacement redirects (CR 614.1)
    /// is no death, so the restated objects are the producer's recorded
    /// departures whose destination was a graveyard, read on their last
    /// known information (CR 608.2h).
    Died,
    /// Cards a card move put onto the battlefield (CR 110.2, 400.7): `if an
    /// Equipment is put onto the battlefield this way`, `if an artifact
    /// entered this way`. Each card became a permanent that keeps the
    /// move's recorded identity, so a restated permanent noun is re-read on
    /// the permanents that are on the battlefield. Only a card move whose
    /// destination is the battlefield produces it; a token creation or any
    /// other entry fails at lowering instead of being counted.
    PutOntoBattlefield,
    /// The creature a blight put its -1/-1 counters on (CR 701.65a): `the
    /// blighted creature`. It stays the same permanent. Only a paid blight
    /// resolution cost names it (`resolution_cost_result`); no instruction
    /// records it yet, so a `blighted this way` restatement fails at
    /// lowering instead of being counted.
    Blighted,
    /// `put into your hand this way`: the cards a card move put into the
    /// ability controller's hand (CR 400.3). Only a move whose destination
    /// is that hand produces it.
    PutIntoYourHand,
}

impl ActionResultVerb {
    /// Whether the restated objects are cards a card move put into a hidden
    /// or graveyard zone (or revealed in place), which a later card action
    /// of the same branch can name as its plural antecedent (`put one of
    /// them into your hand`, CR 608.2c). Permanents that stay on the
    /// battlefield or left it are not such a card collection.
    pub(in crate::oracle::canonical) fn restates_cards(self) -> bool {
        matches!(
            self,
            Self::Milled
                | Self::Discarded
                | Self::Revealed
                | Self::Exiled
                | Self::Drawn
                | Self::PutIntoGraveyard
                | Self::PutIntoYourGraveyard
                | Self::PutIntoYourHand
        )
    }

    pub(in crate::oracle::canonical) const ALL: [Self; 16] = [
        Self::Destroyed,
        Self::Milled,
        Self::Discarded,
        Self::Revealed,
        Self::Exiled,
        Self::Sacrificed,
        Self::Tapped,
        Self::Returned,
        Self::DealtDamage,
        Self::Drawn,
        Self::PutIntoGraveyard,
        Self::PutIntoYourGraveyard,
        Self::Died,
        Self::PutOntoBattlefield,
        Self::Blighted,
        Self::PutIntoYourHand,
    ];

    pub(in crate::oracle::canonical) fn from_word(word: &str) -> Option<Self> {
        match word.to_ascii_lowercase().as_str() {
            "destroyed" => Some(Self::Destroyed),
            "milled" => Some(Self::Milled),
            "discarded" => Some(Self::Discarded),
            "revealed" => Some(Self::Revealed),
            "exiled" => Some(Self::Exiled),
            "sacrificed" => Some(Self::Sacrificed),
            "tapped" => Some(Self::Tapped),
            "returned" => Some(Self::Returned),
            "drawn" => Some(Self::Drawn),
            "blighted" => Some(Self::Blighted),
            _ => None,
        }
    }

    /// The active forms a performer restates (`you discard`, `you exiled`):
    /// present, third person and past tense of the same verb.
    pub(in crate::oracle::canonical) fn from_active_word(word: &str) -> Option<Self> {
        match word.to_ascii_lowercase().as_str() {
            "destroy" | "destroys" => Some(Self::Destroyed),
            "mill" | "mills" => Some(Self::Milled),
            "discard" | "discards" => Some(Self::Discarded),
            "reveal" | "reveals" => Some(Self::Revealed),
            "exile" | "exiles" => Some(Self::Exiled),
            "sacrifice" | "sacrifices" => Some(Self::Sacrificed),
            "tap" | "taps" => Some(Self::Tapped),
            "return" | "returns" => Some(Self::Returned),
            "draw" | "draws" | "drew" => Some(Self::Drawn),
            past => Self::from_word(past),
        }
    }

    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Destroyed => "destroyed",
            Self::Milled => "milled",
            Self::Discarded => "discarded",
            Self::Revealed => "revealed",
            Self::Exiled => "exiled",
            Self::Sacrificed => "sacrificed",
            Self::Tapped => "tapped",
            Self::Returned => "returned",
            Self::DealtDamage => "dealtDamage",
            Self::Drawn => "drawn",
            Self::PutIntoGraveyard => "putIntoGraveyard",
            Self::PutIntoYourGraveyard => "putIntoYourGraveyard",
            Self::Died => "died",
            Self::PutOntoBattlefield => "putOntoBattlefield",
            Self::Blighted => "blighted",
            Self::PutIntoYourHand => "putIntoYourHand",
        }
    }

    pub(in crate::oracle::canonical) fn from_ir_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|verb| verb.ir_name() == name)
    }

    /// Runtime action kinds whose `bind` field records exactly the objects
    /// this verb restates.
    pub(in crate::oracle::canonical) fn runtime_kinds(self) -> &'static [&'static str] {
        match self {
            Self::Destroyed => &["destroyPermanent"],
            Self::Milled => &["mill"],
            // `bind` records the discarded cards (a whole hand included).
            Self::Discarded => &["discardCards", "discardHand"],
            Self::Revealed => &["revealCards", "revealFromTopUntilCount"],
            // `bind` records the cards a card exile moved, and the
            // permanents a permanent exile actually exiled.
            Self::Exiled => &["exileTargetCards", "exilePermanent"],
            Self::Sacrificed => &["sacrificePermanents", "sacrificePermanent"],
            // `bind` records the permanents this tap actually tapped.
            Self::Tapped => &["tapPermanent"],
            // `bind` records the objects this return put into a hand.
            Self::Returned => &["returnToOwnersHand"],
            // `bind` records the permanents its damage events show it
            // dealt damage to.
            Self::DealtDamage => &["dealDamage"],
            // `bind` records the cards the draw put into the hand.
            Self::Drawn => &["drawCards"],
            // `bind` records the cards the mill put into a graveyard.
            Self::PutIntoGraveyard | Self::PutIntoYourGraveyard => &["mill"],
            // `bind` records the permanents destroyed or sacrificed; their
            // departure records say which of them went to a graveyard.
            Self::Died => &[
                "destroyPermanent",
                "sacrificePermanents",
                "sacrificePermanent",
            ],
            // A card move onto the battlefield or into the controller's
            // hand (`records_result`).
            Self::PutOntoBattlefield | Self::PutIntoYourHand => &[],
            // A paid blight cost (`bindPaidObject`), never a runtime action.
            Self::Blighted => &[],
        }
    }

    /// True when the lowered runtime action `effect` runs this verb and its
    /// `bind` records exactly the objects it affected: a kind of
    /// `runtime_kinds`, or a card move whose destination is exile (`exile
    /// the top two cards of your library`, `exile target player's
    /// graveyard`, CR 701.13a), whose `bind` records the moved cards. `put
    /// into your graveyard` restates only a mill of the controller's own
    /// library (CR 400.3).
    pub(in crate::oracle::canonical) fn records_result(self, effect: &serde_json::Value) -> bool {
        match effect["kind"].as_str() {
            Some("mill") if self == Self::PutIntoYourGraveyard => {
                effect["player"]
                    == serde_json::json!({ "kind": "controllerOf", "object": { "kind": "self" } })
            }
            Some(kind) if self.runtime_kinds().contains(&kind) => true,
            Some("moveCards") => match self {
                Self::Exiled => effect["to"]["kind"] == "exile",
                // `bind` records the cards the move put onto the battlefield,
                // which are the permanents they became (CR 110.2).
                Self::PutOntoBattlefield => effect["to"]["kind"] == "battlefield",
                // A surveil's move of its chosen cards (CR 701.25a) puts
                // them into its performer's graveyard; `your` restates only
                // the controller's own graveyard.
                Self::PutIntoGraveyard => effect["to"]["kind"] == "graveyard",
                Self::PutIntoYourGraveyard => {
                    effect["to"]["kind"] == "graveyard"
                        && effect["to"]["player"] == controller_reference()
                }
                Self::PutIntoYourHand => {
                    effect["to"]["kind"] == "hand"
                        && effect["to"]["player"] == controller_reference()
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether the affected objects keep their characteristics where the
    /// action put them (a card moved between card zones), so a restated
    /// card noun can be re-read on the bound objects. A permanent that left
    /// the battlefield (a token ceases to exist) is never re-read.
    pub(in crate::oracle::canonical) const fn preserves_card_characteristics(self) -> bool {
        matches!(
            self,
            Self::Milled
                | Self::Discarded
                | Self::Revealed
                | Self::Exiled
                | Self::Returned
                | Self::Drawn
                | Self::PutIntoGraveyard
                | Self::PutIntoYourGraveyard
                | Self::PutIntoYourHand
        )
    }

    /// Whether the affected objects are still the same permanents on the
    /// battlefield (a tap changes no zone, CR 701.26a), so a restated
    /// permanent noun can be re-read on the bound permanents.
    pub(in crate::oracle::canonical) const fn preserves_permanents(self) -> bool {
        matches!(
            self,
            Self::Tapped | Self::DealtDamage | Self::PutOntoBattlefield | Self::Blighted
        )
    }
}

/// The ability controller as the lowered player reference.
fn controller_reference() -> serde_json::Value {
    serde_json::json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

/// The past participle of a restated action at `offset` (`destroyed`,
/// `milled`, the two-word `dealt damage`), with its width in tokens. A
/// passive `OBJECT is dealt damage this way` names the damage action's
/// recipients; the bare `dealt` of `the damage dealt this way` is not one.
///
/// A participle may restate the destination its producer already has (`put
/// into a graveyard`, `put into their graveyard`, `put into exile`, `returned
/// to their owners' hands`): the destination is part of the participle and
/// filters nothing, except `put into your graveyard`, which only a mill of
/// the controller's own library produces (`PutIntoYourGraveyard`). Any other
/// tail (`exiled from their hand`, an origin that would filter the result)
/// is not read: the width then ends at the bare verb and the caller's `this
/// way` check fails, so the phrase stays unclaimed.
pub(in crate::oracle::canonical) fn action_result_participle_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(ActionResultVerb, usize)> {
    let word = cursor.peek_ahead(offset)?;
    if word.eq_ignore_ascii_case("dealt") {
        return cursor
            .peek_ahead(offset + 1)
            .is_some_and(|next| next.eq_ignore_ascii_case("damage"))
            .then_some((ActionResultVerb::DealtDamage, 2));
    }
    if word.eq_ignore_ascii_case("put") {
        return put_destination_at(cursor, offset + 1).map(|(verb, width)| (verb, 1 + width));
    }
    let verb = ActionResultVerb::from_word(word)?;
    let destination = match verb {
        ActionResultVerb::Returned => owner_hand_destination_width(cursor, offset + 1),
        _ => None,
    };
    Some((verb, 1 + destination.unwrap_or(0)))
}

/// `word` at `offset`, with a curly apostrophe read as a straight one.
fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
}

/// The holder of a restated graveyard at `offset` (`a`, `their`, `your`,
/// `its owner's`, `their owner's|owners'`, `that player's`): its width and
/// whether it is the controller's own (`your`).
fn graveyard_holder_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(usize, bool)> {
    if word_is(cursor, offset, "your") {
        return Some((1, true));
    }
    if word_is(cursor, offset, "its") && word_is(cursor, offset + 1, "owner's")
        || word_is(cursor, offset, "their")
            && (word_is(cursor, offset + 1, "owner's") || word_is(cursor, offset + 1, "owners'"))
        || word_is(cursor, offset, "that") && word_is(cursor, offset + 1, "player's")
    {
        return Some((2, false));
    }
    // `that graveyard`: the demonstrative restates the graveyard the
    // producer named (`... put into their graveyard this way. If one or
    // more creature cards were put into that graveyard this way`); the
    // restated producer's own destination is the filter.
    (word_is(cursor, offset, "a")
        || word_is(cursor, offset, "their")
        || word_is(cursor, offset, "that")
            && (word_is(cursor, offset + 1, "graveyard")
                || word_is(cursor, offset + 1, "graveyards")))
    .then_some((1, false))
}

/// `into HOLDER graveyard(s)` / `into exile` after `put` at `offset`: the
/// restated verb and the destination's width.
fn put_destination_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(ActionResultVerb, usize)> {
    // `onto the battlefield`: the destination of a card move (CR 110.2).
    if word_is(cursor, offset, "onto")
        && word_is(cursor, offset + 1, "the")
        && word_is(cursor, offset + 2, "battlefield")
    {
        return Some((ActionResultVerb::PutOntoBattlefield, 3));
    }
    if !word_is(cursor, offset, "into") {
        return None;
    }
    if word_is(cursor, offset + 1, "exile") {
        return Some((ActionResultVerb::Exiled, 2));
    }
    // `into your hand`: the controller's own hand (CR 400.3).
    if word_is(cursor, offset + 1, "your") && word_is(cursor, offset + 2, "hand") {
        return Some((ActionResultVerb::PutIntoYourHand, 3));
    }
    let (holder, yours) = graveyard_holder_at(cursor, offset + 1)?;
    let zone = offset + 1 + holder;
    (word_is(cursor, zone, "graveyard") || word_is(cursor, zone, "graveyards")).then_some((
        if yours {
            ActionResultVerb::PutIntoYourGraveyard
        } else {
            ActionResultVerb::PutIntoGraveyard
        },
        2 + holder,
    ))
}

/// `to its owner's hand` / `to their owner's|owners' hand(s)` after
/// `returned` at `offset`: the destination every return to an owner's hand
/// has (CR 400.3), so it filters nothing. `to your hand` would filter the
/// returned cards by owner and is not read.
fn owner_hand_destination_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if !word_is(cursor, offset, "to") {
        return None;
    }
    let (holder, yours) = graveyard_holder_at(cursor, offset + 1)?;
    let zone = offset + 1 + holder;
    (holder == 2
        && !yours
        && !word_is(cursor, offset + 1, "that")
        && (word_is(cursor, zone, "hand") || word_is(cursor, zone, "hands")))
    .then_some(2 + holder)
}

/// `this way` at `offset`.
fn this_way_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_is(cursor, offset, "this") && word_is(cursor, offset + 1, "way")
}

/// The zone a restated exile took its cards from (`exiled from their hand
/// this way`, CR 406.3, 400.1). The producer records which of its affected
/// cards left each zone; the adjunct reads that part of the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ResultOriginZone {
    Hand,
    Graveyard,
    Library,
}

impl ResultOriginZone {
    /// The runtime zone kind (`cardsInZone.zone.kind`, `cardExiled.from`).
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Hand => "hand",
            Self::Graveyard => "graveyard",
            Self::Library => "library",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word.to_ascii_lowercase().as_str() {
            "hand" => Some(Self::Hand),
            "graveyard" => Some(Self::Graveyard),
            "library" => Some(Self::Library),
            _ => None,
        }
    }
}

/// The player a restated result names around its verb: `you` (the ability
/// controller) or `they` (the acting player of the enclosing action).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ResultPlayer {
    Controller,
    ActingPlayer,
}

impl ResultPlayer {
    fn at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<Self> {
        if word_is(cursor, offset, "you") {
            Some(Self::Controller)
        } else if word_is(cursor, offset, "they") {
            Some(Self::ActingPlayer)
        } else {
            None
        }
    }
}

/// The adjuncts of a restated result, each an independent slot of the
/// result record (CR 608.2c): the zone the cards left (`from their hand`),
/// the player who performed the action (`cards they exiled`) and the player
/// who controlled the departed permanents (`creatures you controlled that
/// were destroyed`, read on last known information, CR 608.2h). None
/// filters anything a consumer does not lower: each consumer either lowers
/// every slot or fails explicitly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActionResultAdjuncts {
    pub origin: Option<ResultOriginZone>,
    /// `you` in `the origin`'s holder (`from your hand`): the zone of the
    /// ability controller, not of any player whose cards were exiled.
    pub origin_is_controllers: bool,
    pub performer: Option<ResultPlayer>,
    pub last_controller: Option<ResultPlayer>,
}

impl ActionResultAdjuncts {
    pub(in crate::oracle::canonical) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActionResultReferenceNode {
    pub predicate: ObjectPredicate,
    pub verb: ActionResultVerb,
    pub adjuncts: ActionResultAdjuncts,
    /// `two cards that share a color were milled this way`: the counted
    /// quantity is the largest group of restated objects sharing one value
    /// of the characteristic (CR 105.2, 205.3), not every restated object.
    /// Only the action-result condition states it; every other consumer
    /// receives `None`.
    pub sharing: Option<super::SharedCharacteristic>,
    /// `if another Desert was returned this way`: the ability's source is
    /// not one of the counted objects (CR 109.1). Only the action-result
    /// condition states it.
    pub exclude_source: bool,
}

impl ActionResultReferenceNode {
    /// A restated result without adjuncts.
    pub(in crate::oracle::canonical) fn new(
        predicate: ObjectPredicate,
        verb: ActionResultVerb,
    ) -> Self {
        Self {
            predicate,
            verb,
            adjuncts: ActionResultAdjuncts::default(),
            sharing: None,
            exclude_source: false,
        }
    }
}

/// The tail of a restated result after its noun: its verb, its adjuncts and
/// its width in tokens through `this way`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RestatedTail {
    verb: ActionResultVerb,
    adjuncts: ActionResultAdjuncts,
    width: usize,
}

/// `from HOLDER hand|graveyard|library` at `offset`: the origin zone, whether
/// the holder is `your`, and the width. The holder is the shared restated
/// holder vocabulary (`their`, `your`, `its owner's`, `that player's`).
fn origin_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(ResultOriginZone, bool, usize)> {
    if !word_is(cursor, offset, "from") || word_is(cursor, offset + 1, "a") {
        return None;
    }
    let (holder, yours) = graveyard_holder_at(cursor, offset + 1)?;
    let zone = cursor
        .peek_ahead(offset + 1 + holder)
        .and_then(ResultOriginZone::from_word)?;
    Some((zone, yours, 2 + holder))
}

/// `that was|were|is|are` at `offset`: the width of a passive relative.
fn passive_relative_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    (word_is(cursor, offset, "that")
        && ["was", "were", "is", "are"]
            .iter()
            .any(|copula| word_is(cursor, offset + 1, copula)))
    .then_some(2)
}

/// The restated tail at `offset` (see the module grammar). Lexical
/// lookahead only; it proves no producer. A tail whose slots do not compose
/// (an origin after any verb but `exiled`, a performer with a passive
/// relative) is not read, so the phrase stays unclaimed.
fn restated_tail_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<RestatedTail> {
    let mut adjuncts = ActionResultAdjuncts::default();
    let mut at = offset;
    let mut performer_form = false;
    if let Some(player) = ResultPlayer::at(cursor, at)
        && word_is(cursor, at + 1, "controlled")
    {
        // `creatures you controlled that were destroyed`, `... that died`.
        adjuncts.last_controller = Some(player);
        at += 2;
        if !word_is(cursor, at, "that") {
            return None;
        }
    } else if let Some(player) = ResultPlayer::at(cursor, at) {
        // `cards they exiled`: the performer and the active past verb.
        adjuncts.performer = Some(player);
        performer_form = true;
        at += 1;
    }
    let verb = if word_is(cursor, at, "that") && word_is(cursor, at + 1, "died") {
        at += 2;
        ActionResultVerb::Died
    } else {
        if !performer_form {
            if let Some(width) = passive_relative_at(cursor, at) {
                at += width;
            } else if adjuncts.last_controller.is_some() {
                return None;
            }
        }
        let (verb, width) = if performer_form && word_is(cursor, at, "drew") {
            (ActionResultVerb::Drawn, 1)
        } else {
            action_result_participle_at(cursor, at)?
        };
        at += width;
        verb
    };
    if let Some((zone, yours, width)) = origin_at(cursor, at) {
        if verb != ActionResultVerb::Exiled {
            return None;
        }
        adjuncts.origin = Some(zone);
        adjuncts.origin_is_controllers = yours;
        at += width;
    }
    this_way_at(cursor, at).then_some(RestatedTail {
        verb,
        adjuncts,
        width: at + 2 - offset,
    })
}

/// Position of the restated tail when the cursor is at `OBJECTS TAIL` before
/// the end of the clause (`restated_tail_at`).
fn verb_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (1..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| restated_tail_at(cursor, *offset).is_some())
}

pub(in crate::oracle::canonical) fn action_result_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    verb_offset(cursor).is_some()
}

/// Reads `OBJECTS TAIL [that's QUERY]`. The noun phrase is the shared object
/// collection child bounded before the tail; it must name no controller (a
/// past controller is the tail's own `you controlled`). A relative
/// characteristic after `this way` (`cards exiled this way that are creature
/// cards`) restricts the restated noun through the shared object query, as
/// a postnominal relative does. The adjuncts are returned as typed slots;
/// a consumer that does not lower one fails explicitly
/// (`require_no_result_adjuncts`).
pub(in crate::oracle::canonical) fn recognize_action_result_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ActionResultReferenceNode> {
    cursor.enter("action-result.objects");
    let offset = verb_offset(cursor)
        .ok_or_else(|| cursor.fail("an object phrase followed by `VERBed this way`"))?;
    let end = cursor.position() + offset;
    let query = cursor.bounded(end, recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    cursor.enter("action-result.verb");
    let tail = restated_tail_at(cursor, 0)
        .ok_or_else(|| cursor.fail("the past participle of an object-producing action"))?;
    for _ in 0..tail.width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    let predicate = match restated_relative_width(cursor) {
        Some(width) => {
            let relative = recognize_restated_relative(cursor, width)?;
            ObjectPredicate::Intersection(vec![query.predicate, relative])
        }
        None => query.predicate,
    };
    Ok(ActionResultReferenceNode {
        predicate,
        verb: tail.verb,
        adjuncts: tail.adjuncts,
        sharing: None,
        exclude_source: false,
    })
}

/// The refusal of a consumer that lowers only a bare restated result: an
/// origin, a performer or a past controller is never dropped.
pub(in crate::oracle::canonical) fn require_no_result_adjuncts(
    cursor: &mut OracleTokenCursor<'_>,
    reference: &ActionResultReferenceNode,
) -> MachineResult<()> {
    cursor.enter("action-result.adjuncts.unlowered");
    cursor.require(
        reference.adjuncts.is_empty() && reference.verb != ActionResultVerb::Died,
        "a restated result without an origin, performer, past controller or death this consumer lowers",
    )
}

/// The width of a relative copula after `this way`: `that's`, `that is`,
/// `that are`. Lexical lookahead only.
fn restated_relative_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if word_is(cursor, 0, "that's") {
        return Some(1);
    }
    (word_is(cursor, 0, "that") && (word_is(cursor, 1, "is") || word_is(cursor, 1, "are")))
        .then_some(2)
}

/// `that's [a|an] QUERY` after a restated result: the shared object query
/// as the relative characteristic of the restated objects (CR 608.2c). It
/// names no controller and keeps a nominal head; the parent intersects it
/// with the restated noun.
fn recognize_restated_relative(
    cursor: &mut OracleTokenCursor<'_>,
    width: usize,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("action-result.relative.copula");
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&article)?;
    }
    cursor.enter("action-result.relative.characteristic");
    let relative = recognize_object_collection(cursor)?;
    cursor.require(
        !relative.exclude_source
            && relative.controller.is_none()
            && relative.predicate.has_nominal_head(),
        "a relative characteristic without another controller qualifier",
    )?;
    Ok(relative.predicate)
}

/// A quantity an earlier action of the same program produced
/// (`the total life lost this way`, `that many`, `the number of cards
/// revealed this way`, CR 608.2c, 702.101a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionResultQuantity {
    /// The life the players actually lost (prevented loss is not lost).
    LifeLost,
    /// `that many` without an event quantity: the number of objects the
    /// nearest earlier recording action affected, or the count it recorded.
    ObjectCount,
    /// `that much` without an event quantity: the amount the nearest earlier
    /// recording action actually produced (life lost).
    Amount,
    /// `the number of OBJECTS VERBed this way`: the objects the nearest
    /// earlier action of the restated verb affected that satisfy the noun.
    Objects(ActionResultReferenceNode),
    /// `the excess damage dealt this way` (CR 120.4a): the damage beyond
    /// lethal the nearest earlier damage action dealt to a permanent.
    ExcessDamage,
    /// `the creature the opponent controls is dealt excess damage this way`
    /// (CR 120.4a, 701.14): the damage beyond lethal the nearest earlier
    /// fight dealt to its second fighter. The lowering proves that fighter
    /// is the described creature (`fight_excess_damage.rs`).
    ExcessDamageToOpposingFighter,
    /// `the damage dealt this way` (CR 120.3, 608.2c): the total damage the
    /// nearest earlier damage action actually dealt to all its recipients.
    DamageDealt,
    /// `a player is dealt damage this way` (CR 120.3, 608.2c): the number of
    /// distinct players the nearest earlier damage action actually dealt
    /// damage to (prevented damage is not dealt, CR 615.1).
    DamagedPlayers,
    /// `a permanent's ability is countered this way` (CR 113.7, 701.6a):
    /// the battlefield permanents whose activated or triggered ability the
    /// nearest earlier counter action countered (at most one).
    CounteredPermanentSources,
    /// `the result`, `the flip`, `you win` (a clash): a quantity of the
    /// latest random or contested outcome (`keyword_action.rs`), read from
    /// that outcome's definite binding rather than a producer search.
    RandomResult(super::RandomResultQuantity),
    /// `the greatest number of OBJECTS a player VERBed this way`: the
    /// largest count of the restated objects one member of the population
    /// produced with the preceding action of its coordinated list (CR
    /// 608.2c, 101.4). Read only in that list (`member_step_amount`).
    GreatestPerPlayer(ActionResultReferenceNode),
}

/// Where one runtime action records the quantity a reader restates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionResultField {
    /// `bind` records the affected object ids; the reader counts them.
    Objects,
    /// `bind` records an integer amount; the reader reads it.
    Integer,
    /// `bindCountAs` records how many objects the action affected.
    Count,
    /// `bindExcessAs` records the excess damage dealt to a permanent.
    Excess,
    /// `bindExcessToSecondAs` records the excess damage a fight dealt to its
    /// second fighter.
    SecondFighterExcess,
    /// `bindDealtAs` records the total damage the action dealt.
    Dealt,
    /// `bindDamagedPlayersAs` records how many distinct players the action
    /// dealt damage to.
    DamagedPlayers,
}

impl ActionResultField {
    /// The runtime field installed on the producing action.
    pub(in crate::oracle::canonical) const fn ir_field(self) -> &'static str {
        match self {
            Self::Objects | Self::Integer => "bind",
            Self::Count => "bindCountAs",
            Self::Excess => "bindExcessAs",
            Self::SecondFighterExcess => "bindExcessToSecondAs",
            Self::Dealt => "bindDealtAs",
            Self::DamagedPlayers => "bindDamagedPlayersAs",
        }
    }

    /// The runtime numeric expression reading `binding`.
    pub(in crate::oracle::canonical) fn reader(self, binding: &str) -> serde_json::Value {
        match self {
            Self::Objects => serde_json::json!({
                "kind": "countObjects",
                "objects": { "kind": "boundObjects", "binding": binding },
            }),
            Self::Integer
            | Self::Count
            | Self::Excess
            | Self::SecondFighterExcess
            | Self::Dealt
            | Self::DamagedPlayers => {
                serde_json::json!({ "kind": "boundValue", "id": binding })
            }
        }
    }
}

impl ActionResultQuantity {
    pub(in crate::oracle::canonical) const ALL: [Self; 8] = [
        Self::LifeLost,
        Self::ObjectCount,
        Self::Amount,
        Self::ExcessDamage,
        Self::ExcessDamageToOpposingFighter,
        Self::DamageDealt,
        Self::DamagedPlayers,
        Self::CounteredPermanentSources,
    ];

    pub(in crate::oracle::canonical) const fn ir_name(&self) -> &'static str {
        match self {
            Self::LifeLost => "lifeLost",
            Self::ObjectCount => "objectCount",
            Self::Amount => "amount",
            Self::Objects(_) => "objects",
            Self::ExcessDamage => "excessDamage",
            Self::ExcessDamageToOpposingFighter => "excessDamageToOpposingFighter",
            Self::DamageDealt => "damageDealt",
            Self::DamagedPlayers => "damagedPlayers",
            Self::CounteredPermanentSources => "counteredPermanentSources",
            Self::RandomResult(_) => "randomResult",
            Self::GreatestPerPlayer(_) => "greatestPerPlayer",
        }
    }

    /// `that many|much`: its antecedent is the immediately preceding action.
    pub(in crate::oracle::canonical) const fn is_anaphor(&self) -> bool {
        matches!(self, Self::ObjectCount | Self::Amount)
    }

    pub(in crate::oracle::canonical) fn from_ir_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|quantity| quantity.ir_name() == name)
    }

    /// The field through which one lowered runtime action records this
    /// quantity, or `None` when that action records no such quantity. The
    /// table lists only runtime actions whose recorded value is exactly the
    /// affected objects (or their number) in every branch the engine runs.
    pub(in crate::oracle::canonical) fn produced_by(
        &self,
        runtime_kind: &str,
    ) -> Option<ActionResultField> {
        match (self, runtime_kind) {
            (Self::LifeLost | Self::Amount, "loseLife") => Some(ActionResultField::Integer),
            // A number chosen on resolution (CR 608.2d) is the amount or the
            // count a later `that much` / `that many` restates.
            (Self::Amount | Self::ObjectCount, "chooseNumber") => Some(ActionResultField::Integer),
            // A die roll's result (CR 706.2) is the amount or the count a
            // later `that much` / `that many` restates.
            (Self::Amount | Self::ObjectCount, "rollDice") => Some(ActionResultField::Integer),
            (
                Self::ObjectCount,
                "discardCards"
                | "drawCards"
                | "mill"
                | "moveCards"
                | "exilePermanent"
                | "sacrificePermanent"
                | "sacrificePermanents"
                | "createTokens"
                // `bind` records the permanents the tap actually tapped.
                | "tapPermanent",
            ) => Some(ActionResultField::Objects),
            // `Sacrifice any number of Mountains. NAME deals that much
            // damage ...`: after an action that affects objects, `that
            // much` restates how many it affected, as `that many` does.
            // The one fixed permanent of `sacrificePermanent` (`sacrifice
            // NAME and it deals that much damage`) measures no amount: its
            // `that much` restates another quantity and is refused here.
            (
                Self::Amount,
                "discardCards"
                | "mill"
                | "moveCards"
                | "exilePermanent"
                | "sacrificePermanents"
                | "tapPermanent",
            ) => Some(ActionResultField::Objects),
            (Self::ObjectCount, "discardHand") => Some(ActionResultField::Count),
            // `Remove all +1/+1 counters from target creature. Draw that many
            // cards.` (CR 122.1, 608.2c): `bindCountAs` records the number of
            // counters the removal actually took off, 0 when it did not
            // happen. A population removal records none and stays refused by
            // the runtime support check.
            (Self::ObjectCount | Self::Amount, "removeCounters") => Some(ActionResultField::Count),
            (Self::ExcessDamage, "dealDamage") => Some(ActionResultField::Excess),
            (Self::ExcessDamageToOpposingFighter, "fightPermanents") => {
                Some(ActionResultField::SecondFighterExcess)
            }
            (Self::DamageDealt, "dealDamage") => Some(ActionResultField::Dealt),
            (Self::DamagedPlayers, "dealDamage") => Some(ActionResultField::DamagedPlayers),
            // `counterStackObject.bind` records the battlefield permanent
            // whose ability it countered, none for a spell.
            (Self::CounteredPermanentSources, "counterStackObject") => {
                Some(ActionResultField::Objects)
            }
            _ => None,
        }
    }
}

/// `that many|much` once no event quantity applies: the nearest earlier
/// action of the enclosing program is the antecedent. The first action of an
/// outcome body (`If you do, draw that many cards`, `When you do, ... deals
/// that much damage`) names its producing instruction across the connector
/// (CR 608.2c, 603.12): the reader is keyed in the producer index space
/// (`PRIOR_STEP_RESULT_OFFSET`) and the outcome lowering binds it
/// (`resolve_prior_step_quantity_readers`). Any other first action of a
/// program has no antecedent, so the reader fails explicitly instead of
/// counting zero.
pub(in crate::oracle::canonical) fn action_result_anaphor(
    cursor: &mut OracleTokenCursor<'_>,
    much: bool,
) -> MachineResult<super::NumericExpression> {
    // The failure keeps the anaphor's resolve state: no antecedent at all.
    let (index, prior_step, member_step) = cursor
        .binding_environment()
        .map(|environment| {
            (
                environment.effect_index,
                environment.frame.prior_step_amount,
                environment.frame.member_step_amount,
            )
        })
        .unwrap_or((None, false, false));
    let reader = match index {
        // A later action of a population's list restates the preceding
        // member action (`read_member_step_action`), nearer than any
        // earlier action of the enclosing program.
        _ if member_step => Some(super::PRIOR_STEP_RESULT_OFFSET),
        Some(index) if index > 0 => Some(index),
        _ if prior_step => Some(super::PRIOR_STEP_RESULT_OFFSET),
        _ => None,
    };
    let reader = cursor.require_value(
        reader,
        "a numeric value bound by the triggering event or an earlier action of this program",
    )?;
    Ok(super::NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity: if much {
            ActionResultQuantity::Amount
        } else {
            ActionResultQuantity::ObjectCount
        },
    })
}

/// The context an `If you do` / `When you do` body is read in: the first
/// action of the body may restate its producing instruction's measured
/// amount (`that many`, `that much`, CR 608.2c, 603.12). Only the outcome
/// parent calls it; the outcome lowering binds the reader to the producer
/// or fails explicitly.
pub(in crate::oracle::canonical) fn with_prior_step_amount(
    mut context: super::EffectRecognitionContext,
) -> super::EffectRecognitionContext {
    context.frame.prior_step_amount = true;
    context
}

/// Reads one later action of a population's coordinated list (`Each player
/// discards their hand, then draws ...`) with the member-step frame: a
/// `that many` / `that much` or `the greatest number of OBJECTS a player
/// VERBed this way` in it restates the preceding member action (CR 608.2c,
/// 101.4). The enclosing environment is restored on every outcome.
pub(in crate::oracle::canonical) fn read_member_step_action<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = super::installed_binding_environment(cursor);
    environment.frame.member_step_amount = true;
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let result = read(cursor);
    cursor.replace_binding_environment(enclosing);
    result
}

/// The offset of `a player` in `number of OBJECTS a player PARTICIPLE this
/// way` at the cursor, before the end of the clause. Lexical lookahead only.
fn member_result_subject_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !(word_is(cursor, 0, "number") && word_is(cursor, 1, "of")) {
        return None;
    }
    (3..14)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            word_is(cursor, *offset, "a")
                && word_is(cursor, offset + 1, "player")
                && action_result_participle_at(cursor, offset + 2)
                    .is_some_and(|(_, width)| this_way_at(cursor, offset + 2 + width))
        })
}

/// Whether the cursor stands on `number of OBJECTS a player VERBed this way`.
pub(in crate::oracle::canonical) fn member_result_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    member_result_subject_offset(cursor).is_some()
}

/// `number of OBJECTS a player VERBed this way` after `the greatest`: the
/// largest per-member count of the objects the preceding action of a
/// population's list affected (Windfall, CR 608.2c, 101.4). The noun is the
/// shared object collection bounded before `a player`; it names no
/// controller. Outside a population's later action there is no member
/// producer, and the reader fails explicitly.
pub(in crate::oracle::canonical) fn recognize_greatest_member_result_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::NumericExpression> {
    cursor.enter("action-result.member.objects");
    let offset = member_result_subject_offset(cursor)
        .ok_or_else(|| cursor.fail("`number of OBJECTS a player VERBed this way`"))?;
    let end = cursor.position() + offset;
    cursor.consume_phrase(&["number", "of"])?;
    let query = cursor.bounded(end, recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    cursor.enter("action-result.member.subject");
    cursor.consume_phrase(&["a", "player"])?;
    cursor.enter("action-result.verb");
    let (verb, width) = action_result_participle_at(cursor, 0)
        .ok_or_else(|| cursor.fail("the past participle of an object-producing action"))?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.consume_phrase(&["this", "way"])?;
    cursor.enter("action-result.member.reader");
    let member_step = cursor
        .binding_environment()
        .is_some_and(|environment| environment.frame.member_step_amount);
    cursor.require(
        member_step,
        "a later action of a population's list whose preceding member action the phrase restates",
    )?;
    Ok(super::NumericExpression::ActionResultQuantity {
        reader_effect: super::PRIOR_STEP_RESULT_OFFSET,
        quantity: ActionResultQuantity::GreatestPerPlayer(ActionResultReferenceNode::new(
            query.predicate,
            verb,
        )),
    })
}

/// `OBJECTS VERBed this way` as a count read inside an action's arguments
/// (`the number of cards revealed this way`). The reader is the action being
/// read; the program lowering binds the nearest earlier action of the verb,
/// or fails explicitly. The first action of a program has no antecedent.
pub(in crate::oracle::canonical) fn recognize_action_result_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::NumericExpression> {
    let reference = recognize_action_result_reference(cursor)?;
    cursor.enter("action-result.count.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier action of this program whose affected objects the phrase restates",
    )?;
    Ok(super::NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity: ActionResultQuantity::Objects(reference),
    })
}

/// `the [total] [amount of] life lost this way`.
pub(in crate::oracle::canonical) fn action_result_quantity_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let mut offset = 1;
    if word(offset, "total") {
        offset += 1;
    }
    if word(offset, "amount") && word(offset + 1, "of") {
        offset += 2;
    }
    word(0, "the") && word(offset, "life") && word(offset + 1, "lost")
}

/// Reads `the [total] [amount of] life lost this way`. The action being read
/// is the binding environment's; the program parent resolves the producing
/// action among the earlier ones when it lowers the program, and fails
/// explicitly when none produces the quantity.
pub(in crate::oracle::canonical) fn recognize_action_result_quantity(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::NumericExpression> {
    cursor.enter("action-result.quantity");
    cursor.consume("the")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("total"))
    {
        cursor.consume("total")?;
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("amount"))
    {
        cursor.consume_phrase(&["amount", "of"])?;
    }
    cursor.consume_phrase(&["life", "lost", "this", "way"])?;
    cursor.enter("action-result.quantity.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index);
    let reader = cursor.require_value(
        reader,
        "an action of a program whose earlier actions it restates",
    )?;
    Ok(super::NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity: ActionResultQuantity::LifeLost,
    })
}

/// How a restated noun relates to the producing action's own object set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionResultFilter {
    /// Every affected object satisfies the noun; count the whole result.
    All,
    /// A card filter applied to the affected cards in their new zone. Only
    /// used where the action moves cards whose characteristics are unchanged.
    Cards(ObjectPredicate),
    /// A restated result read through a slot of the producer's record: the
    /// part that left one zone, the departures to a graveyard, or the
    /// permanents a player controlled as they last existed (CR 608.2c,
    /// 608.2h). The lowering reads each slot or fails explicitly.
    Restated(RestatedResultFilter),
}

/// How a restated noun is re-read on the affected objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RestatedNoun {
    /// The producer guarantees the noun.
    All,
    /// A card filter on cards that keep their characteristics.
    Cards(ObjectPredicate),
    /// A permanent filter on the departed permanents' last known
    /// information (CR 608.2h).
    LastKnown(ObjectPredicate),
}

/// The slots of a restated result the producer records (see
/// `ActionResultAdjuncts`), resolved against one producing action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RestatedResultFilter {
    pub noun: RestatedNoun,
    /// The zone the cards left; the lowering proves the producer could take
    /// cards from it (and from the controller's zone for `your`).
    pub origin: Option<ResultOriginZone>,
    pub origin_is_controllers: bool,
    /// `creatures you controlled`: the last known controller.
    pub last_controller: Option<ResultPlayer>,
    /// `that died`: departures whose destination was a graveyard.
    pub died: bool,
}

/// The restated noun is guaranteed by the antecedent's own predicate when it
/// is the generic domain noun, the same predicate, or one operand of its
/// intersection (`creature` after `creatures with flying`).
fn guaranteed_by(noun: &ObjectPredicate, antecedent: &ObjectPredicate) -> bool {
    let generic = matches!(
        noun,
        ObjectPredicate::ObjectKind(ObjectKind::Permanent | ObjectKind::Card)
    );
    generic
        || noun == antecedent
        || matches!(antecedent, ObjectPredicate::Intersection(operands) if operands.contains(noun))
}

/// The verb restating one action of a quantified population's list.
fn quantified_action_restates(
    verb: ActionResultVerb,
    action: &super::QuantifiedPlayerAction,
) -> bool {
    use super::QuantifiedPlayerAction as Action;
    match action {
        Action::Discard(_) | Action::Hand(super::PlayerHandVerb::Discard) => {
            verb == ActionResultVerb::Discarded
        }
        Action::Hand(super::PlayerHandVerb::Reveal) => verb == ActionResultVerb::Revealed,
        Action::Sacrifice(_) => {
            matches!(verb, ActionResultVerb::Sacrificed | ActionResultVerb::Died)
        }
        Action::Mill(_) => matches!(
            verb,
            ActionResultVerb::Milled | ActionResultVerb::PutIntoGraveyard
        ),
        Action::Draw(_) => verb == ActionResultVerb::Drawn,
        Action::Life(_) | Action::Counters(_) | Action::Vote(_) | Action::Status(_) => false,
    }
}

/// True when `effect` is an action whose affected objects `verb` restates.
/// An action a performer runs (`defending player reveals ...`) and a
/// population's one action of the verb (`each other player discards a
/// card`, every member's result together, CR 101.4) are such actions too.
pub(in crate::oracle::canonical) fn action_result_verb_produced_by(
    verb: ActionResultVerb,
    effect: &LocalEffectNode,
) -> bool {
    match effect {
        LocalEffectNode::Performed(node) => {
            return action_result_verb_produced_by(verb, &node.effect);
        }
        LocalEffectNode::QuantifiedPlayerAction(node) => {
            return node
                .actions
                .iter()
                .filter(|action| quantified_action_restates(verb, action))
                .count()
                == 1;
        }
        _ => {}
    }
    match verb {
        ActionResultVerb::Destroyed => match effect {
            LocalEffectNode::DestroyCollection(_) | LocalEffectNode::DestroyReferencedSet(_) => {
                true
            }
            LocalEffectNode::ZoneChange(node) => node.action == ZoneChangeAction::Destroy,
            _ => false,
        },
        ActionResultVerb::Milled => matches!(
            effect,
            LocalEffectNode::MillCards(_)
                | LocalEffectNode::PlayerAction(PlayerActionNode {
                    action: SingularPlayerAction::Mill(_),
                    ..
                })
        ),
        ActionResultVerb::Revealed => matches!(
            effect,
            LocalEffectNode::CardAction(
                super::CardActionNode::Reveal(_) | super::CardActionNode::RevealUntil { .. }
            )
        ),
        // `discard N cards`, `discard your hand` (CR 701.9b).
        ActionResultVerb::Discarded => matches!(
            effect,
            LocalEffectNode::DiscardCards(_)
                | LocalEffectNode::PlayerAction(PlayerActionNode {
                    action: SingularPlayerAction::Discard(_)
                        | SingularPlayerAction::Hand(super::PlayerHandVerb::Discard),
                    ..
                })
        ),
        ActionResultVerb::Exiled => match effect {
            LocalEffectNode::TargetCardZoneChange(node) => {
                node.action == CardZoneChangeAction::Exile
            }
            // `exile target creature`, `exile all white creatures`: the
            // permanents an exile took off the battlefield (CR 406.3).
            LocalEffectNode::ZoneChange(node) => node.action == ZoneChangeAction::Exile,
            LocalEffectNode::SelectedPermanents(node) => {
                node.action == super::SelectedPermanentAction::Exile
            }
            // `exile the top two cards of your library`, `exile all creature
            // cards from target player's graveyard`: a card move to exile.
            LocalEffectNode::CardAction(super::CardActionNode::Move { destination, .. }) => {
                destination.zone == super::CardZoneName::Exile
            }
            // `Search target player's graveyard, hand, and library for ...
            // and exile them`: the found cards moved to exile.
            LocalEffectNode::ControllerLibrarySearch(search)
            | LocalEffectNode::OptionalLibrarySearch(search) => {
                search.destination == super::SearchDestination::Zone(super::CardZoneName::Exile)
            }
            _ => false,
        },
        ActionResultVerb::Sacrificed => matches!(
            effect,
            LocalEffectNode::Sacrifice(SacrificeEffectNode::Selected { .. })
                | LocalEffectNode::PlayerAction(PlayerActionNode {
                    action: SingularPlayerAction::Sacrifice(_),
                    ..
                })
        ),
        // A chosen set the tap action taps (`tap any number of untapped
        // creatures you control`).
        ActionResultVerb::Tapped => matches!(
            effect,
            LocalEffectNode::SelectedPermanents(node)
                if node.action == super::SelectedPermanentAction::Tap
        ),
        // A chosen set returned to its owners' hands (`return any number of
        // Mountains you control to their owner's hand`).
        ActionResultVerb::Returned => matches!(
            effect,
            LocalEffectNode::SelectedPermanents(node)
                if node.action == super::SelectedPermanentAction::ReturnToOwnerHand
        ),
        // A damage action (`deals 3 damage to any target`); its recipients
        // are read from the damage it actually dealt.
        ActionResultVerb::DealtDamage => matches!(effect, LocalEffectNode::DealDamage(_)),
        // A draw (`draw X cards`, `target player draws two cards`).
        ActionResultVerb::Drawn => matches!(
            effect,
            LocalEffectNode::DrawCards(_)
                | LocalEffectNode::OptionalDrawCards(_)
                | LocalEffectNode::PlayerAction(PlayerActionNode {
                    action: SingularPlayerAction::Draw(_),
                    ..
                })
        ),
        // `put into a graveyard` restates a mill's destination; `put into
        // your graveyard` too, the lowering proving the mill is the
        // controller's own (`records_result`).
        // A surveil puts its chosen cards into its performer's graveyard
        // (CR 701.25a).
        ActionResultVerb::PutIntoGraveyard | ActionResultVerb::PutIntoYourGraveyard => {
            action_result_verb_produced_by(ActionResultVerb::Milled, effect)
                || matches!(effect, LocalEffectNode::Surveil(_))
        }
        // `You may put a land card from among them into your hand`: a card
        // move whose destination is a hand.
        ActionResultVerb::PutIntoYourHand => matches!(
            effect,
            LocalEffectNode::CardAction(super::CardActionNode::Move { destination, .. })
                if destination.zone == super::CardZoneName::Hand
        ),
        // A death restates an action that removed permanents to a graveyard
        // (CR 700.4); which of them died is read from their departures.
        ActionResultVerb::Died => {
            action_result_verb_produced_by(ActionResultVerb::Destroyed, effect)
                || action_result_verb_produced_by(ActionResultVerb::Sacrificed, effect)
        }
        // `You may put an Aura or Equipment card from among them onto the
        // battlefield`: a card move whose destination is the battlefield.
        ActionResultVerb::PutOntoBattlefield => matches!(
            effect,
            LocalEffectNode::CardAction(super::CardActionNode::Move { destination, .. })
                if destination.zone == super::CardZoneName::Battlefield
        ),
        // Only a paid blight resolution cost names its creature.
        ActionResultVerb::Blighted => false,
    }
}

/// The typed amount one action of a program produces (CR 608.2c), which a
/// later quantity reader (`that many`, `that much`, `the number of cards
/// discarded this way`, `the damage dealt this way`) may restate. It is a
/// classification of the parsed action only: the program lowering still
/// proves that the lowered runtime action records it (`produced_by`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionResultAmount {
    /// The objects the action affected with this verb (cards discarded,
    /// creatures sacrificed, cards revealed), counted.
    AffectedObjects(ActionResultVerb),
    /// The damage the action dealt (CR 120.3, 120.4).
    DamageDealt,
    /// The life the action's players lost (CR 119.3).
    LifeLost,
    /// The life the action's players gained (CR 119.10).
    LifeGained,
    /// The cards the action's player drew (CR 121.1).
    CardsDrawn,
}

/// The typed amount `effect` produces, or `None` when it produces no amount
/// a quantity reader restates. An object-producing action reports the verb
/// its affected objects are restated with (`action_result_verb_produced_by`);
/// damage, life changes and draws report their own amount. The
/// `numeric-quantities` readers call this accessor instead of matching the
/// action kinds themselves.
#[allow(dead_code)]
pub(in crate::oracle::canonical) fn action_result_amount(
    effect: &LocalEffectNode,
) -> Option<ActionResultAmount> {
    match effect {
        LocalEffectNode::DealDamage(_) => return Some(ActionResultAmount::DamageDealt),
        LocalEffectNode::LoseLife(_) => return Some(ActionResultAmount::LifeLost),
        LocalEffectNode::GainLife(_) => return Some(ActionResultAmount::LifeGained),
        LocalEffectNode::DrawCards(_)
        | LocalEffectNode::OptionalDrawCards(_)
        | LocalEffectNode::PlayerAction(PlayerActionNode {
            action: SingularPlayerAction::Draw(_),
            ..
        }) => return Some(ActionResultAmount::CardsDrawn),
        LocalEffectNode::Performed(node) => return action_result_amount(&node.effect),
        _ => {}
    }
    ActionResultVerb::ALL
        .into_iter()
        .find(|verb| action_result_verb_produced_by(*verb, effect))
        .map(ActionResultAmount::AffectedObjects)
}

/// Resolves the latest earlier action (the last action is the one being
/// scaled) of the restated verb, and the filter its noun needs. A nearer
/// producer of an unsupported form is still the antecedent: it is never
/// skipped in favour of an older action.
pub(in crate::oracle::canonical) fn resolve_action_result_antecedent(
    effects: &[LocalEffectNode],
    reference: &ActionResultReferenceNode,
) -> Option<(usize, ActionResultFilter)> {
    let (_, earlier) = effects.split_last()?;
    let (index, effect) = earlier
        .iter()
        .enumerate()
        .rev()
        .find(|(_, effect)| action_result_verb_produced_by(reference.verb, effect))?;
    // `put into your graveyard this way` restates only a mill of the
    // controller's own library (CR 400.3): another player's milled cards
    // went to that player's graveyard and are never counted here.
    if reference.verb == ActionResultVerb::PutIntoYourGraveyard
        && !matches!(
            effect,
            LocalEffectNode::PlayerAction(PlayerActionNode {
                player: super::PlayerEffectSubject::Controller,
                action: SingularPlayerAction::Mill(_),
            })
        )
        && !matches!(
            effect,
            LocalEffectNode::Surveil(surveil)
                if surveil.player == super::LocalPlayerReference::Controller
        )
    {
        return None;
    }
    let noun = antecedent_noun(effect, reference)?;
    Some((index, restated_filter(effect, reference, noun)?))
}

/// How the producer `effect` re-reads the restated noun (CR 608.2c): a noun
/// its own selection guarantees is the whole result; cards that keep their
/// characteristics are re-read where they are; permanents a removal took
/// off the battlefield are read on their last known information (CR
/// 608.2h). A tapped or returned selection keeps its guaranteed noun only.
fn antecedent_noun(
    effect: &LocalEffectNode,
    reference: &ActionResultReferenceNode,
) -> Option<RestatedNoun> {
    let predicate = &reference.predicate;
    // The moved cards are permanents now (CR 400.7): only the generic noun
    // counts them here; a characteristic is re-read by the condition
    // lowering on the permanents, never as a card filter.
    if reference.verb == ActionResultVerb::PutOntoBattlefield {
        return matches!(
            predicate,
            ObjectPredicate::ObjectKind(ObjectKind::Card | ObjectKind::Permanent)
        )
        .then_some(RestatedNoun::All);
    }
    let card_noun = || {
        if *predicate == ObjectPredicate::ObjectKind(ObjectKind::Card) {
            Some(RestatedNoun::All)
        } else if predicate.is_in_domain(ObjectKind::Card) {
            Some(RestatedNoun::Cards(predicate.clone()))
        } else {
            None
        }
    };
    let removed = |antecedent: &ObjectPredicate| {
        if guaranteed_by(predicate, antecedent) {
            Some(RestatedNoun::All)
        } else if predicate.is_in_domain(ObjectKind::Permanent) {
            Some(RestatedNoun::LastKnown(predicate.clone()))
        } else {
            None
        }
    };
    match effect {
        // The action its performer runs is the producer's own action.
        LocalEffectNode::Performed(node) => antecedent_noun(&node.effect, reference),
        // Every member's result of the population's one action of the verb.
        LocalEffectNode::QuantifiedPlayerAction(node) => {
            match node
                .actions
                .iter()
                .find(|action| quantified_action_restates(reference.verb, action))?
            {
                super::QuantifiedPlayerAction::Sacrifice(sacrifice) => {
                    removed(&sacrifice.object.predicate)
                }
                _ => card_noun(),
            }
        }
        // Destroyed permanents leave the battlefield (tokens cease to exist),
        // so their noun is never re-read in the new zone.
        LocalEffectNode::DestroyCollection(node) => removed(&node.objects.predicate),
        // Tapped permanents stay on the battlefield and returned ones left
        // it; either way only the noun the selection's own query guarantees
        // is counted, never a characteristic re-read afterwards.
        LocalEffectNode::SelectedPermanents(node) => {
            guaranteed_by(predicate, &node.operand.query.predicate).then_some(RestatedNoun::All)
        }
        // Sacrificed permanents left the battlefield.
        LocalEffectNode::Sacrifice(SacrificeEffectNode::Selected { object, .. }) => {
            removed(&object.predicate)
        }
        LocalEffectNode::PlayerAction(PlayerActionNode {
            action: SingularPlayerAction::Sacrifice(sacrifice),
            ..
        }) => removed(&sacrifice.object.predicate),
        // Destroyed targets left the battlefield as well; the noun is one
        // every declared slot's own predicate guarantees, else read on last
        // known information.
        LocalEffectNode::ZoneChange(node) => {
            let guaranteed = node.target.slots.iter().all(|slot| match &slot.selector {
                super::TargetSelector::Object(antecedent)
                | super::TargetSelector::ControlledObject {
                    predicate: antecedent,
                    ..
                } => guaranteed_by(predicate, antecedent),
                _ => false,
            });
            if guaranteed {
                Some(RestatedNoun::All)
            } else if node.action == ZoneChangeAction::Destroy
                && predicate.is_in_domain(ObjectKind::Permanent)
            {
                Some(RestatedNoun::LastKnown(predicate.clone()))
            } else {
                None
            }
        }
        // Exiled target cards keep their characteristics in exile; milled
        // and discarded cards in the graveyard, drawn cards in the hand.
        LocalEffectNode::TargetCardZoneChange(_)
        | LocalEffectNode::PlayerAction(_)
        | LocalEffectNode::DiscardCards(_)
        | LocalEffectNode::MillCards(_)
        | LocalEffectNode::DrawCards(_)
        | LocalEffectNode::OptionalDrawCards(_)
        | LocalEffectNode::CardAction(_)
        | LocalEffectNode::ControllerLibrarySearch(_)
        | LocalEffectNode::OptionalLibrarySearch(_)
        | LocalEffectNode::Surveil(_) => card_noun(),
        _ => None,
    }
}

/// Whether `performer` is the player who performed `effect`: the
/// controller performs an imperative action and a player action whose
/// subject is `you`; `they` restates a single performer's action. A
/// population's member result has no per-member record here (`each player
/// discards a card. If you discarded a card this way`): `false`.
fn performed_by(effect: &LocalEffectNode, performer: ResultPlayer) -> bool {
    match (effect, performer) {
        (LocalEffectNode::Performed(node), ResultPlayer::ActingPlayer) => {
            node.performer.single_player()
        }
        (LocalEffectNode::Performed(_) | LocalEffectNode::QuantifiedPlayerAction(_), _) => false,
        (LocalEffectNode::PlayerAction(node), ResultPlayer::Controller) => {
            matches!(node.player, super::PlayerEffectSubject::Controller)
        }
        (LocalEffectNode::DiscardCards(node), ResultPlayer::Controller) => {
            matches!(node.player, super::PlayerEffectSubject::Controller)
        }
        (LocalEffectNode::DrawCards(node), ResultPlayer::Controller) => {
            node.player == super::LocalPlayerReference::Controller
        }
        // Every other action is an imperative of the controller's (CR
        // 608.2c): the controller searches (`player` names the searched
        // zones' owner), exiles, destroys, sacrifices or reveals.
        (_, ResultPlayer::Controller) => true,
        _ => false,
    }
}

/// The filter of the restated result against its producer: a bare noun
/// keeps the established `All` / `Cards` reading; adjuncts compose with the
/// noun as slots of the producer's record. A performer restates the
/// producer's own performer (it filters nothing and must match); an origin
/// reads cards of an exile; a past controller or a death reads permanents a
/// removal took off the battlefield. Any other combination is refused.
fn restated_filter(
    effect: &LocalEffectNode,
    reference: &ActionResultReferenceNode,
    noun: RestatedNoun,
) -> Option<ActionResultFilter> {
    let adjuncts = reference.adjuncts;
    let died = reference.verb == ActionResultVerb::Died;
    if adjuncts
        .performer
        .is_some_and(|performer| !performed_by(effect, performer))
    {
        return None;
    }
    if adjuncts.origin.is_none() && adjuncts.last_controller.is_none() && !died {
        return Some(match noun {
            RestatedNoun::All => ActionResultFilter::All,
            RestatedNoun::Cards(predicate) => ActionResultFilter::Cards(predicate),
            noun @ RestatedNoun::LastKnown(_) => {
                ActionResultFilter::Restated(RestatedResultFilter {
                    noun,
                    origin: None,
                    origin_is_controllers: false,
                    last_controller: None,
                    died: false,
                })
            }
        });
    }
    let card_result = !matches!(noun, RestatedNoun::LastKnown(_));
    let removal = matches!(
        reference.verb,
        ActionResultVerb::Destroyed | ActionResultVerb::Sacrificed | ActionResultVerb::Died
    );
    if adjuncts.origin.is_some() && (!card_result || reference.verb != ActionResultVerb::Exiled)
        || (adjuncts.last_controller.is_some() || died)
            && (!removal || matches!(noun, RestatedNoun::Cards(_)))
    {
        return None;
    }
    Some(ActionResultFilter::Restated(RestatedResultFilter {
        noun,
        origin: adjuncts.origin,
        origin_is_controllers: adjuncts.origin_is_controllers,
        last_controller: adjuncts.last_controller,
        died,
    }))
}

/// Lexical lookahead for the active voice of an action-result condition:
/// `you VERB QUANTITY NOUN this way` before the end of the clause
/// (`If you discard a creature card this way`, `If you exiled a land card
/// this way`, `If you sacrifice an Island this way`).
pub(in crate::oracle::canonical) fn active_action_result_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "you")
        && ((cursor
            .peek_ahead(1)
            .and_then(ActionResultVerb::from_active_word)
            .is_some()
            && active_result_end(cursor).is_some())
            || active_put_destination(cursor).is_some())
}

/// `you put QUANTITY NOUN DESTINATION this way` (`If you put a card into
/// your graveyard this way`, `If you put an artifact onto the battlefield
/// this way`): the offset of the destination after the noun, the verb it
/// restates and its width. The destination is the shared restated `put`
/// destination (`put_destination_at`), immediately followed by `this way`;
/// the noun may be long (`a card with mana value less than or equal to the
/// amount of life you gained this turn`), so the clause, not a fixed
/// window, bounds the scan. Lexical lookahead only.
fn active_put_destination(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, ActionResultVerb, usize)> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !(word(0, "you") && word(1, "put")) {
        return None;
    }
    (3..40)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | ";" | ":"))
                && (!word(offset - 1, ",")
                    || super::coordinated_characteristic_comma(cursor, offset - 1))
        })
        .find_map(|offset| {
            let (verb, width) = put_destination_at(cursor, offset)?;
            (word(offset + width, "this") && word(offset + width + 1, "way"))
                .then_some((offset, verb, width))
        })
}

/// Offset of `this` in `... this way` before the end of the clause.
fn active_result_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (2..14)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
                && cursor
                    .peek_ahead(offset + 1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("way"))
        })
}

/// `you VERB QUANTITY NOUN this way` (CR 608.2c): the same comparison as the
/// passive `QUANTITY NOUN was VERBed this way`, whose performer the active
/// subject restates. The program lowering binds the nearest earlier action
/// of the verb, or fails when there is none.
pub(in crate::oracle::canonical) fn recognize_active_action_result_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    if let Some((destination, verb, width)) = active_put_destination(cursor) {
        return recognize_active_put_result_atom(cursor, destination, verb, width);
    }
    cursor.enter("condition.action-result.active.subject");
    let end = active_result_end(cursor)
        .map(|offset| cursor.position() + offset)
        .ok_or_else(|| cursor.fail("an active `you VERB OBJECTS this way` clause"))?;
    cursor.consume("you")?;
    cursor.enter("condition.action-result.active.verb");
    let verb = cursor
        .peek()
        .and_then(ActionResultVerb::from_active_word)
        .ok_or_else(|| {
            cursor.fail("`discard`, `exile`, `sacrifice`, `mill`, `reveal` or `destroy`")
        })?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.enter("condition.action-result.active.quantity");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.action-result.active.objects");
    let query = cursor.bounded(end, recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    cursor.consume_phrase(&["this", "way"])?;
    let (operator, value) = threshold_comparison(threshold);
    // `you` restates the producer's performer: a population loop's union of
    // every member's result is not the controller's own (`performed_by`).
    let mut reference = ActionResultReferenceNode::new(query.predicate, verb);
    reference.adjuncts.performer = Some(ResultPlayer::Controller);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::ActionResultObjects(reference),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// `you put QUANTITY NOUN DESTINATION this way` (CR 608.2c): the restated
/// cards a move to that destination put there, compared like the other
/// active restatements. The noun is the shared object collection bounded
/// before the destination; the destination is the restated verb itself and
/// filters nothing beyond what its producer proves (`records_result`).
fn recognize_active_put_result_atom(
    cursor: &mut OracleTokenCursor<'_>,
    destination: usize,
    verb: ActionResultVerb,
    width: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.action-result.active-put.subject");
    let destination = cursor.position() + destination;
    cursor.consume_phrase(&["you", "put"])?;
    cursor.enter("condition.action-result.active-put.quantity");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.action-result.active-put.objects");
    // The restated cards are filtered as the resolving ability checks the
    // condition (CR 608.2c): a comparison may read any amount with a value
    // by then (`a card with mana value less than or equal to the amount of
    // life you gained this turn`), not the source's own state.
    let query = cursor.bounded(destination, |cursor| {
        super::recognize_object_collection_in_context(
            cursor,
            super::ObjectQueryContext::resolution(false),
        )
    })?;
    cursor.enter("condition.action-result.active-put.objects");
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    cursor.require(
        cursor.position() == destination,
        "the restated destination right after the noun",
    )?;
    cursor.enter("condition.action-result.active-put.destination");
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.consume_phrase(&["this", "way"])?;
    let (operator, value) = threshold_comparison(threshold);
    let mut reference = ActionResultReferenceNode::new(query.predicate, verb);
    reference.adjuncts.performer = Some(ResultPlayer::Controller);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::ActionResultObjects(reference),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// `When you VERB a|an|one or more NOUN this way,` / `When a|an|one or more
/// NOUN is|are VERBed this way,`: a reflexive triggered ability (CR 603.12)
/// whose event is the earlier instruction's own action, restricted to the
/// objects that action affected that satisfy the noun. It triggers once,
/// when at least one such object exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ReflexiveResultNode {
    pub verb: ActionResultVerb,
    pub predicate: ObjectPredicate,
    /// `one or more`: one trigger for any number of objects. `a`/`an`: the
    /// singular event, which a single affected object makes unambiguous.
    pub one_or_more: bool,
}

/// Lexical: the width (with its comma) of a reflexive result connector at
/// `offset`, or `None`. It commits nothing.
pub(in crate::oracle::canonical) fn reflexive_result_connector_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<usize> {
    let word = |index: usize| cursor.peek_ahead(offset + index);
    let is = |index: usize, expected: &str| {
        word(index).is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !is(0, "when") {
        return None;
    }
    let this = (1..20)
        .take_while(|index| word(*index).is_some_and(|raw| raw != "." && raw != ","))
        .find(|index| is(*index, "this") && is(index + 1, "way") && is(index + 2, ","))?;
    let active = is(1, "you")
        && word(2)
            .and_then(ActionResultVerb::from_active_word)
            .is_some();
    let passive = this >= 3
        && word(this - 1)
            .and_then(ActionResultVerb::from_word)
            .is_some()
        && (is(this - 2, "is") || is(this - 2, "are"));
    (active || passive).then_some(this + 3)
}

/// Reads a reflexive result connector (`reflexive_result_connector_at`),
/// its comma included. The noun is the shared object collection bounded
/// before `this way` (active) or the copula (passive); it names no
/// controller, and the verb is a restated action verb.
pub(in crate::oracle::canonical) fn recognize_reflexive_result_connector(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReflexiveResultNode> {
    cursor.enter("reflexive-result.connector");
    let width = reflexive_result_connector_at(cursor, 0).ok_or_else(|| {
        cursor.fail("`When you VERB OBJECTS this way,` or `When OBJECTS are VERBed this way,`")
    })?;
    let this = cursor.position() + width - 3;
    cursor.consume("when")?;
    let active = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"));
    let mut verb = None;
    if active {
        cursor.enter("reflexive-result.active.verb");
        cursor.consume("you")?;
        let raw = cursor.peek().unwrap_or_default().to_owned();
        verb = Some(
            ActionResultVerb::from_active_word(&raw)
                .ok_or_else(|| cursor.fail("a restated action verb"))?,
        );
        cursor.consume(&raw)?;
    }
    cursor.enter("reflexive-result.quantity");
    let one_or_more = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("one"))
    {
        cursor.consume_phrase(&["one", "or", "more"])?;
        true
    } else {
        let article = cursor
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
            .ok_or_else(|| cursor.fail("`a`, `an` or `one or more`"))?
            .to_owned();
        cursor.consume(&article)?;
        false
    };
    cursor.enter("reflexive-result.objects");
    let noun_end = if active { this } else { this - 2 };
    let query = cursor.bounded(noun_end, recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    if !active {
        cursor.enter("reflexive-result.passive.verb");
        let copula = if one_or_more { "are" } else { "is" };
        cursor.consume(copula)?;
        let raw = cursor.peek().unwrap_or_default().to_owned();
        verb = Some(
            ActionResultVerb::from_word(&raw)
                .ok_or_else(|| cursor.fail("a restated past participle"))?,
        );
        cursor.consume(&raw)?;
    }
    cursor.enter("reflexive-result.this-way");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.consume(",")?;
    Ok(ReflexiveResultNode {
        verb: verb.expect("the active or passive verb was read"),
        predicate: query.predicate,
        one_or_more,
    })
}

/// The width of a restated token creation at the cursor, and whether it is
/// denied: `you created a|an|one or more token(s) this way`, `you didn't|did
/// not create a|an|any token(s) this way` (CR 111.1, 608.2c). Lexical only.
fn created_tokens_condition_width(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    let word = |offset: usize| {
        cursor
            .peek_ahead(offset)
            .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase())
    };
    if word(0).as_deref() != Some("you") {
        return None;
    }
    let (negated, mut offset) = match (word(1).as_deref(), word(2).as_deref(), word(3).as_deref()) {
        (Some("created"), _, _) => (false, 2),
        (Some("didn't"), Some("create"), _) => (true, 3),
        (Some("did"), Some("not"), Some("create")) => (true, 4),
        _ => return None,
    };
    match (
        word(offset).as_deref(),
        word(offset + 1).as_deref(),
        word(offset + 2).as_deref(),
    ) {
        (Some("a" | "an"), _, _) => offset += 1,
        (Some("any"), _, _) if negated => offset += 1,
        (Some("one"), Some("or"), Some("more")) => offset += 3,
        _ => return None,
    }
    if !matches!(word(offset).as_deref(), Some("token" | "tokens")) {
        return None;
    }
    offset += 1;
    (word(offset).as_deref() == Some("this") && word(offset + 1).as_deref() == Some("way"))
        .then_some((offset + 2, negated))
}

/// Lexical lookahead for a restated token creation
/// (`created_tokens_condition_width`).
pub(in crate::oracle::canonical) fn created_tokens_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    created_tokens_condition_width(cursor).is_some()
}

/// `you created a token this way` / `you didn't create a token this way`
/// (CR 111.1, 608.2c): whether the creation an earlier step of the program
/// wrote created any token. A creation that was not performed (a declined
/// permission, a false gate) created none. `produced` is the parent's proof
/// that an earlier step of the program created tokens; without it the
/// restatement names no action and fails here.
pub(in crate::oracle::canonical) fn recognize_created_tokens_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
    produced: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.action-result.created-tokens");
    let (width, negated) = created_tokens_condition_width(cursor).ok_or_else(|| {
        cursor.fail("`you created a token this way` or `you didn't create a token this way`")
    })?;
    cursor.enter("condition.action-result.created-tokens.producer");
    cursor.require(
        produced,
        "an earlier step of this program whose last action created tokens",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    let (operator, value) = if negated {
        (super::NumericComparisonOperator::Equal, 0)
    } else {
        (super::NumericComparisonOperator::GreaterThanOrEqual, 1)
    };
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::CreatedTokens,
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// Lexical lookahead for `excess damage was|is dealt ... this way`.
pub(in crate::oracle::canonical) fn excess_damage_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "excess") && word(1, "damage") && (word(2, "was") || word(2, "is")) && word(3, "dealt")
}

/// `excess damage was dealt [to that creature|to it|to a permanent] this
/// way` (CR 120.4a, 608.2c): the damage beyond lethal that the nearest
/// earlier damage action of the program dealt is greater than zero. Excess
/// damage exists only for a permanent recipient, so `a permanent` restates
/// no other filter; a narrower noun (`a creature`) is not proven by the
/// recorded amount and fails explicitly. The program lowering binds the
/// producing action or fails; the first action of a program has none.
pub(in crate::oracle::canonical) fn recognize_excess_damage_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.excess-damage.subject");
    cursor.consume_phrase(&["excess", "damage"])?;
    let copula = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&copula)?;
    cursor.consume("dealt")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("to"))
    {
        cursor.enter("condition.excess-damage.recipient");
        cursor.consume("to")?;
        let determiner = cursor.peek().unwrap_or_default().to_ascii_lowercase();
        match determiner.as_str() {
            "it" => cursor.consume("it")?,
            "that" => {
                cursor.consume("that")?;
                let noun = cursor.peek().unwrap_or_default().to_owned();
                cursor.require(
                    ["creature", "permanent", "planeswalker"]
                        .iter()
                        .any(|expected| noun.eq_ignore_ascii_case(expected)),
                    "the permanent the damage action dealt damage to",
                )?;
                cursor.consume(&noun)?;
            }
            "a" => {
                cursor.consume("a")?;
                cursor.consume("permanent")?;
            }
            _ => {
                return Err(cursor.fail("`to it`, `to that PERMANENT` or `to a permanent`"));
            }
        }
    }
    cursor.enter("condition.excess-damage.scope");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.enter("condition.excess-damage.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier damage action of this program whose excess damage the condition reads",
    )?;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
            reader_effect: reader,
            quantity: ActionResultQuantity::ExcessDamage,
        }),
        operator: super::NumericComparisonOperator::GreaterThan,
        right: ConditionNumber::Integer(0),
    }))
}

/// Lexical lookahead for `the creature the|an opponent controls is|was dealt
/// excess damage`.
pub(in crate::oracle::canonical) fn opposing_fighter_excess_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &[&str]| {
        cursor.peek_ahead(offset).is_some_and(|raw| {
            expected
                .iter()
                .any(|candidate| raw.eq_ignore_ascii_case(candidate))
        })
    };
    word(0, &["the"])
        && word(1, &["creature"])
        && word(2, &["the", "an"])
        && word(3, &["opponent"])
        && word(4, &["controls"])
        && word(5, &["is", "was"])
        && word(6, &["dealt"])
        && word(7, &["excess"])
}

/// `the creature the opponent controls is dealt excess damage this way`
/// after a fight (CR 120.4a, 701.14, 608.2c): the excess damage that fight
/// dealt to the described fighter is greater than zero. The program lowering
/// binds the fight and proves which fighter is described, or fails.
pub(in crate::oracle::canonical) fn recognize_opposing_fighter_excess_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.opposing-fighter-excess.subject");
    cursor.advance_to(cursor.position() + 7)?;
    cursor.enter("condition.opposing-fighter-excess.scope");
    cursor.consume_phrase(&["excess", "damage", "this", "way"])?;
    cursor.enter("condition.opposing-fighter-excess.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier fight of this program whose excess damage the condition reads",
    )?;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
            reader_effect: reader,
            quantity: ActionResultQuantity::ExcessDamageToOpposingFighter,
        }),
        operator: super::NumericComparisonOperator::GreaterThan,
        right: ConditionNumber::Integer(0),
    }))
}

/// Lexical lookahead for `a player is|was dealt damage this way` and `one
/// or more players are|were dealt damage this way`.
pub(in crate::oracle::canonical) fn damaged_player_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    damaged_player_subject_width(cursor).is_some_and(|width| {
        let copula = matches!(
            cursor
                .peek_ahead(width)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("is" | "was" | "are" | "were")
        );
        copula && word_is(cursor, width + 1, "dealt") && word_is(cursor, width + 2, "damage")
    })
}

/// The width of the counted player subject of a damaged-player condition:
/// `a player` (2) or `one or more players` (4). Any other player noun (`an
/// opponent`, `target player`) is not this subject: the recorded count does
/// not test it.
fn damaged_player_subject_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if word_is(cursor, 0, "a") && word_is(cursor, 1, "player") {
        return Some(2);
    }
    (word_is(cursor, 0, "one")
        && word_is(cursor, 1, "or")
        && word_is(cursor, 2, "more")
        && word_is(cursor, 3, "players"))
    .then_some(4)
}

/// `a player is dealt damage this way`, `one or more players were dealt
/// damage this way` (CR 120.3, 608.2c): the number of distinct players the
/// nearest earlier damage action of the program actually dealt damage to is
/// at least one. The program lowering binds that action's
/// `bindDamagedPlayersAs` or fails; the first action of a program has none.
/// The governed branch may name the damaged player (`they`) only through the
/// singular target slot the damage action declared
/// (`publish_preposed_condition_antecedent`).
pub(in crate::oracle::canonical) fn recognize_damaged_player_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.damaged-player.subject");
    let width = damaged_player_subject_width(cursor)
        .ok_or_else(|| cursor.fail("`a player` or `one or more players`"))?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("condition.damaged-player.verb");
    let copula = cursor.peek().unwrap_or_default().to_ascii_lowercase();
    cursor.require(
        matches!(copula.as_str(), "is" | "was" | "are" | "were"),
        "`is|was|are|were dealt damage`",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.consume_phrase(&["dealt", "damage"])?;
    cursor.enter("condition.damaged-player.scope");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.enter("condition.damaged-player.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier damage action of this program whose damaged players the condition counts",
    )?;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
            reader_effect: reader,
            quantity: ActionResultQuantity::DamagedPlayers,
        }),
        operator: super::NumericComparisonOperator::GreaterThan,
        right: ConditionNumber::Integer(0),
    }))
}

/// Lexical lookahead for `a permanent's ability is|was countered this way`.
pub(in crate::oracle::canonical) fn countered_permanent_ability_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "a")
        && (word_is(cursor, 1, "permanent's") || word_is(cursor, 1, "permanent\u{2019}s"))
        && word_is(cursor, 2, "ability")
        && (word_is(cursor, 3, "is") || word_is(cursor, 3, "was"))
        && word_is(cursor, 4, "countered")
}

/// `a permanent's ability is countered this way` (CR 113.7, 701.6a): the
/// nearest earlier counter action of the program countered an activated or
/// triggered ability whose source is still a battlefield permanent. The
/// program lowering binds that action's `bind` or fails; the first action
/// of a program has none. The governed branch names that permanent (`that
/// permanent`) through `publish_preposed_condition_antecedent`.
pub(in crate::oracle::canonical) fn recognize_countered_permanent_ability_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.countered-ability.subject");
    cursor.require(
        countered_permanent_ability_condition_starts(cursor),
        "`a permanent's ability is countered`",
    )?;
    for _ in 0..5 {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("condition.countered-ability.scope");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.enter("condition.countered-ability.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier counter action of this program whose countered ability the condition reads",
    )?;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
            reader_effect: reader,
            quantity: ActionResultQuantity::CounteredPermanentSources,
        }),
        operator: super::NumericComparisonOperator::GreaterThan,
        right: ConditionNumber::Integer(0),
    }))
}

/// The reader effect of a countered-permanent-ability condition
/// (`recognize_countered_permanent_ability_condition_atom`), when
/// `condition` is exactly that atom.
pub(in crate::oracle::canonical) fn countered_permanent_ability_reader(
    condition: &super::ConditionNode,
) -> Option<usize> {
    match condition {
        super::BooleanConditionNode::Atom(ConditionAtom::Compare(ConditionComparison {
            left:
                ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
                    reader_effect,
                    quantity: ActionResultQuantity::CounteredPermanentSources,
                }),
            ..
        })) => Some(*reader_effect),
        _ => None,
    }
}

/// Whether `condition` is exactly one damaged-player count
/// (`recognize_damaged_player_condition_atom`): its governed branch proves
/// that the damage action's one declared target is a player (CR 608.2c).
pub(in crate::oracle::canonical) fn is_damaged_player_condition(
    condition: &super::ConditionNode,
) -> bool {
    matches!(
        condition,
        super::BooleanConditionNode::Atom(ConditionAtom::Compare(ConditionComparison {
            left: ConditionNumber::Expression(super::NumericExpression::ActionResultQuantity {
                quantity: ActionResultQuantity::DamagedPlayers,
                ..
            }),
            ..
        }))
    )
}

/// Words a restated object may use in place of the producer's own words:
/// anaphors and articles naming the same object (`the card` for `it`, `a
/// card` for `a Food card`).
const RESTATED_OBJECT_WORDS: &[&str] = &[
    "it", "them", "the", "that", "those", "a", "an", "card", "cards",
];

/// `If you don't|didn't VERB RESTATEMENT [this way] ,` at `offset`: the declined
/// outcome of the producer written between the absolute positions
/// `producer_start` and `producer_end`, restating its instruction instead of
/// writing a bare `If you don't` (`If you don't put the card into your hand,`
/// after `you may reveal it and put it into your hand`; `If you don't draw a
/// card this way,` after `draw a card if ...`, CR 608.2c). The restated verb
/// is a verb of the producer, and every other restated word is one of the
/// producer's words after that verb or an anaphor or article naming the
/// same object: `If you don't put it into your graveyard` after `put it into
/// your hand` restates nothing. Returns the connector's width with its comma.
/// Lexical lookahead only; it commits nothing.
pub(in crate::oracle::canonical) fn restated_declined_connector_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    producer_start: usize,
    producer_end: usize,
) -> Option<usize> {
    if !cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("if"))
    {
        return None;
    }
    restated_declined_clause_width(cursor, offset + 1, producer_start, producer_end)
        .map(|width| width + 2)
}

/// `you don't|didn't VERB RESTATEMENT [this way]` at `offset`, before the
/// comma that closes it: the clause of a restated declined outcome (see
/// `restated_declined_connector_at`) without its introducer. Returns the
/// clause's width, its comma excluded. Lexical lookahead only.
pub(in crate::oracle::canonical) fn restated_declined_clause_width(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    producer_start: usize,
    producer_end: usize,
) -> Option<usize> {
    let word = |index: usize| cursor.peek_ahead(offset + index);
    let is = |index: usize, expected: &str| {
        word(index).is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    // `don't` or the past `didn't` (`If you didn't put a card onto the
    // battlefield this way,`): both deny the restated instruction.
    if !(is(0, "you")
        && word(1).is_some_and(|raw| {
            let raw = raw.replace('\u{2019}', "'");
            raw.eq_ignore_ascii_case("don't") || raw.eq_ignore_ascii_case("didn't")
        }))
    {
        return None;
    }
    let lemma = word(2)
        .and_then(super::lookup_effect_verb)
        .filter(|(_, forms)| forms.contains(&super::VerbForm::Base))
        .map(|(entry, _)| entry.lemma)?;
    // The restatement ends at the clause's comma, within its sentence.
    let comma = (3..23)
        .take_while(|index| word(*index).is_some_and(|raw| raw != "."))
        .find(|index| word(*index) == Some(","))?;
    let mut restated = (3..comma).filter_map(word).collect::<Vec<_>>();
    let this_way = restated.len() >= 2
        && restated[restated.len() - 2].eq_ignore_ascii_case("this")
        && restated[restated.len() - 1].eq_ignore_ascii_case("way");
    if this_way {
        restated.truncate(restated.len() - 2);
    }
    // The producer's words after its first verb of the same lemma, read at
    // their absolute positions: the connector reader runs after the
    // producer was consumed (`read_outcome_connector`), the lookahead
    // before it.
    if producer_start > producer_end {
        return None;
    }
    let producer = cursor
        .token_slice(producer_start, producer_end)
        .iter()
        .map(|token| token.raw.as_str())
        .collect::<Vec<_>>();
    // CR 701.19b: a library search may find nothing, so `you don't put a
    // card into your hand this way` after a performed search restates its
    // result, not the declined option; it is not this connector.
    if this_way
        && producer
            .iter()
            .any(|raw| raw.eq_ignore_ascii_case("search") || raw.eq_ignore_ascii_case("searches"))
    {
        return None;
    }
    let verb = producer.iter().position(|raw| {
        super::lookup_effect_verb(raw).is_some_and(|(entry, _)| entry.lemma == lemma)
    })?;
    let available = producer[verb + 1..]
        .iter()
        .map(|raw| raw.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    restated
        .iter()
        .all(|raw| {
            let raw = raw.to_ascii_lowercase();
            available.contains(&raw) || RESTATED_OBJECT_WORDS.contains(&raw.as_str())
        })
        .then_some(comma)
}

/// What an earlier instruction's performance records for a `PERFORMER
/// VERB RESTATEMENT this way` condition whose verb restates no object set
/// the restated-result readers count (CR 608.2c). The verb comes from the
/// shared lexicon; each record names the runtime action that runs exactly
/// when the restated action happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PerformedActionRecord {
    /// A search whose searched zones included its performer's library (CR
    /// 701.23a): the search's `recordLibrarySearch` action runs then and
    /// only then (an `and/or` search that leaves the library out records
    /// nothing). A search that found no card still searched (CR 701.23b).
    LibrarySearch,
}

impl PerformedActionRecord {
    pub(in crate::oracle::canonical) const ALL: [Self; 1] = [Self::LibrarySearch];

    /// The record of `lemma` restated with `object` (the words between the
    /// verb and `this way`) for `performer`, or `None` when the runtime
    /// keeps no record of that performance.
    fn of(lemma: super::VerbLemma, performer: ResultPlayer, object: &[&str]) -> Option<Self> {
        let holder = match performer {
            ResultPlayer::Controller => "your",
            ResultPlayer::ActingPlayer => "their",
        };
        match (lemma, object) {
            (super::VerbLemma::Search, [possessor, zone])
                if possessor.eq_ignore_ascii_case(holder)
                    && zone.eq_ignore_ascii_case("library") =>
            {
                Some(Self::LibrarySearch)
            }
            _ => None,
        }
    }

    /// The IR name of the record a pending outcome carries.
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::LibrarySearch => "librarySearch",
        }
    }

    /// The runtime action kind that runs exactly when the action happened.
    pub(in crate::oracle::canonical) const fn runtime_kind(self) -> &'static str {
        match self {
            Self::LibrarySearch => "recordLibrarySearch",
        }
    }
}

/// `you search your library this way`, `they search their library this
/// way`: the restated performance of an earlier instruction, by its
/// performer (`you`, the controller; `they`, the acting player of that
/// instruction).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PerformedActionNode {
    pub record: PerformedActionRecord,
    pub performer: ResultPlayer,
}

/// Lemmas whose `PERFORMER VERB ... this way` restatement this reader owns.
/// An object-producing verb is the restated-result readers' (`you discard a
/// creature card this way`), and a cast restates a casting permission,
/// whose cost rider its own parent reads.
fn performed_action_lemma(raw: &str) -> Option<super::VerbLemma> {
    if ActionResultVerb::from_active_word(raw).is_some() {
        return None;
    }
    super::lookup_effect_verb(raw)
        .filter(|(_, forms)| {
            forms.contains(&super::VerbForm::Base) || forms.contains(&super::VerbForm::Past)
        })
        .map(|(entry, _)| entry.lemma)
        .filter(|lemma| *lemma == super::VerbLemma::Search)
}

/// Lexical lookahead for `you|they VERB ... this way` whose verb restates
/// a performance (`performed_action_lemma`) before the end of the clause.
pub(in crate::oracle::canonical) fn performed_action_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ResultPlayer::at(cursor, 0).is_some()
        && cursor
            .peek_ahead(1)
            .and_then(performed_action_lemma)
            .is_some()
        && active_result_end(cursor).is_some()
}

/// `you search your library this way` (CR 608.2c): whether an earlier
/// instruction performed the restated action. The restatement must name
/// what the runtime records for the verb (`PerformedActionRecord::of`);
/// anything else fails here instead of reading another action's record.
/// The program lowering binds the nearest earlier producer of the record
/// or fails.
pub(in crate::oracle::canonical) fn recognize_performed_action_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.action-outcome.performed.subject");
    let end = active_result_end(cursor)
        .ok_or_else(|| cursor.fail("a `PERFORMER VERB ... this way` clause"))?;
    let performer = ResultPlayer::at(cursor, 0)
        .ok_or_else(|| cursor.fail("`you` or `they`, the performer of the restated action"))?;
    cursor.enter("condition.action-outcome.performed.verb");
    let lemma = cursor
        .peek_ahead(1)
        .and_then(performed_action_lemma)
        .ok_or_else(|| cursor.fail("a restated action verb of the shared lexicon"))?;
    let object = (2..end)
        .filter_map(|offset| cursor.peek_ahead(offset).map(str::to_owned))
        .collect::<Vec<_>>();
    let object = object.iter().map(String::as_str).collect::<Vec<_>>();
    cursor.enter("condition.action-outcome.performed.record");
    let record = PerformedActionRecord::of(lemma, performer, &object).ok_or_else(|| {
        cursor.fail(
            "a restated action whose performance the runtime records (`search your library`, `search their library`)",
        )
    })?;
    for _ in 0..end {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.consume_phrase(&["this", "way"])?;
    Ok(ConditionAtom::ActionOutcome(
        super::ActionOutcomeNode::Performed(PerformedActionNode { record, performer }),
    ))
}

/// The identity of a restated verb: an effect-verb lemma or an intransitive
/// keyword action (`it connives`), whatever form either is written in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RestatedVerb {
    Lemma(super::VerbLemma),
    Keyword(super::PermanentKeywordAction),
}

/// Verbs whose restated event is not the instruction's performance: an
/// object dealing damage (damage can be prevented, CR 615) and the event
/// verbs of a later occurrence (entering, leaving, dying, becoming,
/// attacking, blocking, casting).
const UNRESTATED_LEMMAS: &[super::VerbLemma] = &[
    super::VerbLemma::Deal,
    super::VerbLemma::Enter,
    super::VerbLemma::Leave,
    super::VerbLemma::Die,
    super::VerbLemma::Become,
    super::VerbLemma::Attack,
    super::VerbLemma::Block,
    super::VerbLemma::Cast,
];

fn restated_verb(raw: &str) -> Option<RestatedVerb> {
    super::lookup_effect_verb(raw)
        .map(|(entry, _)| entry.lemma)
        .filter(|lemma| !UNRESTATED_LEMMAS.contains(lemma))
        .map(RestatedVerb::Lemma)
        .or_else(|| {
            super::PermanentKeywordAction::from_subject_verb(raw).map(RestatedVerb::Keyword)
        })
}

/// `When SUBJECT VERB [RESTATEMENT] this way ,` at `offset` (CR 603.12): a
/// reflexive ability whose event restates the instruction written between
/// the absolute positions `producer_start` and `producer_end` (`it connives.
/// When it connives this way,`, `Search your library ... When you search
/// your library this way,`). The subject is `you` or an anaphor of the
/// acting object, the verb is a verb of the producer, and every other
/// restated word is one of the producer's words after that verb or an
/// anaphor or article. It means `When you do,`: it triggers when the
/// instruction is performed. A producer that writes a permission (`You may
/// cast that card this turn. When you cast a spell this way,`) grants a
/// later action instead and is never restated here. Lexical lookahead only;
/// returns the connector's width with its comma.
pub(in crate::oracle::canonical) fn restated_reflexive_connector_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    producer_start: usize,
    producer_end: usize,
) -> Option<usize> {
    let word = |index: usize| cursor.peek_ahead(offset + index);
    let is = |index: usize, expected: &str| {
        word(index).is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !(is(0, "when") && (is(1, "you") || is(1, "it") || is(1, "they"))) {
        return None;
    }
    let verb = word(2).and_then(restated_verb)?;
    let this = (3..20)
        .take_while(|index| word(*index).is_some_and(|raw| raw != "." && raw != ","))
        .find(|index| is(*index, "this") && is(index + 1, "way") && is(index + 2, ","))?;
    // The producer is read at its absolute positions: the connector reader
    // runs after the producer was consumed (`read_outcome_connector`).
    let producer = cursor
        .token_slice(producer_start, producer_end)
        .iter()
        .map(|token| token.raw.as_str())
        .collect::<Vec<_>>();
    if producer.iter().any(|raw| raw.eq_ignore_ascii_case("may")) {
        return None;
    }
    let position = producer
        .iter()
        .position(|raw| restated_verb(raw) == Some(verb))?;
    let available = producer[position + 1..]
        .iter()
        .map(|raw| raw.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    (3..this)
        .filter_map(word)
        .all(|raw| {
            let raw = raw.to_ascii_lowercase();
            available.contains(&raw) || RESTATED_OBJECT_WORDS.contains(&raw.as_str())
        })
        .then_some(this + 3)
}

/// One target an earlier action of the program declared and then VERBed
/// (`Exile target creature`, `Return target creature card from your
/// graveyard to your hand`, CR 115.1, 608.2c): the producer record a
/// definite description restates (`the creature exiled this way`, `the
/// card returned this way`). A permanent target is read through its
/// declared slot, last known information once it left the battlefield (CR
/// 608.2h); a card target a card zone change moved is the object that move
/// produced (CR 400.7), the same reference `that card` names
/// (`moved_card_target_reference`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct VerbedTarget {
    pub verb: ActionResultVerb,
    pub effect_index: usize,
    pub reference: super::PermanentEffectReference,
    pub selector: super::TargetSelector,
}

/// The verb a targeted permanent zone change restates (`destroyed`,
/// `exiled`, `returned` to its owner's hand). A move to a library has no
/// participle of this vocabulary.
fn zone_change_verb(action: ZoneChangeAction) -> Option<ActionResultVerb> {
    match action {
        ZoneChangeAction::Exile => Some(ActionResultVerb::Exiled),
        ZoneChangeAction::Destroy => Some(ActionResultVerb::Destroyed),
        ZoneChangeAction::Move(super::ZoneChangeDestination::OwnerHand) => {
            Some(ActionResultVerb::Returned)
        }
        ZoneChangeAction::Move(super::ZoneChangeDestination::OwnerLibrary(_)) => None,
    }
}

/// The verb a card target's move restates: an exile (CR 701.13a) or a
/// return to a hand. A move onto the battlefield made a permanent (the
/// moved-permanent antecedent names it); any other destination has no
/// participle of this vocabulary.
fn card_move_verb(zone: super::CardZoneName) -> Option<ActionResultVerb> {
    match zone {
        super::CardZoneName::Exile => Some(ActionResultVerb::Exiled),
        super::CardZoneName::Hand => Some(ActionResultVerb::Returned),
        _ => None,
    }
}

/// The targets of one action that it declared and VERBed, each exactly one
/// object (a slot of `up to` or several objects names no single one).
fn verbed_targets_of(effect: &LocalEffectNode, effect_index: usize) -> Vec<VerbedTarget> {
    let card = |verb: ActionResultVerb, predicate: &ObjectPredicate| VerbedTarget {
        verb,
        effect_index,
        reference: super::PermanentEffectReference::ActionResult(super::ActionResultReference {
            effect_index,
            permanent: false,
        }),
        selector: super::TargetSelector::Object(predicate.clone()),
    };
    match effect {
        LocalEffectNode::ZoneChange(node) => zone_change_verb(node.action)
            .map(|verb| {
                node.target
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, slot)| {
                        slot.cardinality.minimum == 1
                            && slot.cardinality.maximum == 1
                            && slot.count.is_none()
                    })
                    .map(|(slot_index, slot)| VerbedTarget {
                        verb,
                        effect_index,
                        reference: super::PermanentEffectReference::Target(super::TargetBinding {
                            effect_index,
                            slot_index,
                        }),
                        selector: slot.selector.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        LocalEffectNode::TargetCardZoneChange(change)
            if change.cardinality == super::ExpressedTargetCardinality::EXACTLY_ONE =>
        {
            let verb = match change.action {
                CardZoneChangeAction::Exile => Some(ActionResultVerb::Exiled),
                CardZoneChangeAction::Move(super::CardZoneDestination::ControllerHand) => {
                    Some(ActionResultVerb::Returned)
                }
                CardZoneChangeAction::Move(super::CardZoneDestination::TargetOwnerLibraryTop) => {
                    None
                }
            };
            verb.map(|verb| vec![card(verb, &change.predicate)])
                .unwrap_or_default()
        }
        LocalEffectNode::CardAction(super::CardActionNode::Move {
            cards: super::CardOperandNode::Targets(target),
            destination,
        }) if !target.unbounded
            && target.cardinality == super::ExpressedTargetCardinality::EXACTLY_ONE =>
        {
            card_move_verb(destination.zone)
                .map(|verb| vec![card(verb, &target.predicate)])
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Every target the program's actions declared and VERBed so far, in
/// program order (`BindingEnvironment::verbed_targets`). The program parent
/// publishes it (`publish_program_antecedents`); the definite description
/// reader names the one whose verb and nominal it restates.
pub(in crate::oracle::canonical) fn program_verbed_targets(
    effects: &[LocalEffectNode],
) -> Vec<VerbedTarget> {
    effects
        .iter()
        .enumerate()
        .flat_map(|(effect_index, effect)| verbed_targets_of(effect, effect_index))
        .collect()
}

#[cfg(test)]
#[path = "action_result_tests.rs"]
mod tests;
