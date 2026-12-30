//! Player events (CR 603.2): one shared actor, then one or more verbs the
//! actor performs.
//!
//! ```text
//! PlayerEvent  := Actor FixedVerb
//!               | Actor ObjectVerb ("or" ObjectVerb)* CardObject
//!               | Actor NamedVerb ("or" NamedVerb)*
//!               | Actor LifeClause    (the shared clause, `clause.rs`)
//!               | Actor "activate(s)" AbilityQuery
//!               | Actor "tap(s)" PermanentObject "for mana"
//!               | Actor "commit(s) a crime"
//!               | Actor OutcomeVerb               -- random and contested outcomes
//!               | Actor "proliferate(s)" | Actor "complete(s) a dungeon"
//!               | Actor "exert(s)" PermanentObject
//!               | Actor "mill(s)" CardObject                 -- CR 701.17
//!               | CardObject ("is" | "are") "milled"         -- any player's mill
//!               | Actor "lose(s)" "the" "game"               -- CR 104.3
//!               | Actor "shuffle(s)" ("their"|"your") "library" -- CR 701.24
//!               | "the" "Ring" "tempts" Actor                -- CR 701.54a
//!               | Actor "crank(s)" CONTRAPTION | Actor "assemble(s) a Contraption"
//!                                                  -- Unstable, `contraption.rs`
//! OutcomeVerb  := "roll(s)" DieRoll | ("win(s)" | "lose(s)") "a coin flip"
//!               | "clash(es)" ["and win(s)"] | "win(s) a clash"
//! DieRoll      := "a die" | "one or more dice"
//!               | "a" N ["or higher" | "or lower"] ["on a die"]
//! Actor        := "you" | "a player" | "an opponent" | "one or more" PLAYERS
//! FixedVerb    := "draw(s) a card" | "attack(s)" | ...
//! ObjectVerb   := "discard(s)" | "cycle(s)"
//! CardObject   := ("a" | "an" | "another") CardQuery
//! NamedVerb    := a keyword action whose catalog entry publishes a completed
//!                 named action (CR 701.22d scry, 701.25 surveil, ...)
//! AbilityQuery := ("a" | "an") ["loyalty"] "ability"
//!                 ["that isn't a mana ability"]
//!
//! AttackDeclaration := Actor "attack(s) with" QuantifiedAttackers
//! PlayerAttack      := Actor "attack(s)" AttackedRecipient
//!                      ["with" QuantifiedAttackers]   -- the shared attack event
//! AttackedRecipient := Attacked ("or" Attacked)*    -- after `attack(s)`
//! Attacked          := Actor | ("a" | "an") PermanentQuery
//! ReceivedDamage    := "you're" "dealt" [KIND] "damage"
//!                    | [KIND] "damage" "is" "dealt" "to" Actor
//! CausedAction      := StackSelector "causes" Actor "to" ObjectVerb CardObject
//! CardObject        := ("a" | "an" | "another") CardQuery
//!                    | "one" "or" "more" CardCollection | "this card"
//! ```
//!
//! After `or`, an occurrence without a subject shares the player actor of
//! the occurrence before it (`you play a land or cast a spell`); the event
//! clause reads it with `recognize_player_event_predicate`.
//!
//! Actor, verbs and the card object are independent attributes. A union
//! selects one event occurrence; it shares the actor and the object. Every
//! verb is a lexicon lemma read in the actor's agreement.
use crate::oracle::ability_catalog::{
    AbilityCategory, AbilitySignalPolicy, lookup_exact_lexeme, lookup_registry,
};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ArgumentFrame, ClauseAction, ClauseAmountPolicy, ClauseArguments, ClauseFrame, ClauseModality,
    ClauseSubjectPolicy, ClauseTense, DamageArguments, DamageClauseArguments, DamageKind,
    EventActorScope, EventMultiplicity, LIFE_LEMMAS, LocalObjectReference, LocalTriggerEventNode,
    ObjectKind, ObjectQueryNode, QuantifiedEventSubjectNode, TargetPlayerLifeAction, VerbAgreement,
    VerbLemma, Voice, consume_lemma, is_verb_form, recognize_clause, recognize_object_query,
    recognize_operand_verb, recognize_quantified_event_subject, recognize_supplied_damage_clause,
    supplied_damage_frame, try_recognize_event_actor_scope, try_recognize_plural_event_actor_scope,
};

/// The kind of activated ability an activation event names. Each is a
/// property the runtime records for the activation (CR 602.2, 605.1a, 606.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActivatedAbilityKind {
    /// `an ability`, `an ability of SOURCE` (CR 602.2): any activated
    /// ability, mana abilities included (CR 605.3a: activating a mana
    /// ability is still activating an ability).
    Any,
    /// `an ability that isn't a mana ability` (CR 605.1a), or `an ability,
    /// if it isn't a mana ability,` whose intervening condition reads the
    /// same static property of the activated ability (CR 603.4).
    NonMana,
    /// `a loyalty ability` (CR 606.3): never a mana ability.
    Loyalty,
    /// `an exhaust ability`, `a boast ability`: an ability the activation
    /// keyword labels (CR 702.142a, 702.177a, 702.193a), the ability class
    /// the activated rule records.
    Labelled(super::ActivationKeyword),
}

/// One declaration of attackers (CR 508.1) as a trigger event: the attacking
/// player, the attackers it must contain (shared numeric bound and object
/// query) and, for a coordinated subject (`SOURCE and at least N other
/// creatures attack`), the source among them. It is one event per
/// declaration, never one per attacker (CR 603.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct AttackDeclarationNode {
    pub attacker: EventActorScope,
    /// The attackers beyond the source; their bound is `PerEvent`.
    pub attackers: QuantifiedEventSubjectNode,
    pub source: Option<LocalObjectReference>,
    /// `attack with SOURCE and/or ATTACKERS` (CR 508.1, 603.2c): the source
    /// attacking is itself enough, one event per declaration.
    pub source_alternative: bool,
}

/// One alternative of the object an attacking creature attacks (CR 506.2,
/// 508.1b): a player relative to the ability controller, or a planeswalker
/// or battle read by the shared object query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttackedRecipientNode {
    Player(EventActorScope),
    /// `a player who controls eight or more lands` (CR 506.2): a player in
    /// the relation, restricted by the shared player relative predicate
    /// (`player_set.rs`), evaluated on the attacked player when the attack
    /// is declared.
    PlayerWhere {
        actor: EventActorScope,
        query: super::PlayerPopulationQueryNode,
    },
    Permanent(ObjectQueryNode),
}

/// Player-event verbs. Each is a vocabulary atom; the actor, the object and
/// the lowering to a runtime event are independent concepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerEventAction {
    GainLife,
    LoseLife,
    /// `pay life` (CR 119.4): one payment of life; the life paid is lost.
    PayLife,
    DrawCard,
    Attack,
    FaceDilemma,
    BeDealtDamage(DamageKind),
    /// `discard CARD` (CR 701.9).
    DiscardCard,
    /// `cycle CARD` (CR 702.29): activating a cycling ability.
    CycleCard,
    /// A keyword action that publishes one completed named action, by its
    /// catalog identity (`scry`, `surveil`, ...).
    NamedAction(&'static str),
    /// `activate ABILITY` (CR 602.2), with the kind of ability activated.
    ActivateAbility(ActivatedAbilityKind),
    /// `tap PERMANENT for mana` (CR 106.11a, 605.1a): activating a mana
    /// ability of that permanent with {T} in its cost. The permanent is
    /// the event's `permanent` object.
    TapForMana,
    /// `commit a crime` (CR 700.13).
    CommitCrime,
    /// `play(s) a land` (CR 305.1): the special action of playing a land.
    PlayLand,
    /// `unlock this door` (CR 709.5): the special action unlocking the door
    /// of the Room face that owns the ability.
    UnlockSourceDoor,
    /// `fully unlock a Room` (CR 709.5): unlocking a door leaves that Room
    /// with every door unlocked.
    FullyUnlockRoom,
    /// `expend N` (CR 701.58): the player spends their Nth total mana to
    /// cast spells this turn.
    Expend(i64),
    /// `roll a die`, `roll a 5 or higher`, `roll one or more dice` (CR 706):
    /// one roll of the acting player, with the result filter it names.
    RollDie(DieRollFilter),
    /// `win a coin flip` / `lose a coin flip` (CR 705.2): one flip the
    /// acting player won or lost.
    FlipCoin {
        won: bool,
    },
    /// `clash` / `clash and win` / `win a clash` (CR 701.30): every
    /// clashing player clashes; `won` restricts to the clash winner.
    Clash {
        won: bool,
    },
    /// `proliferate` (CR 701.34): one proliferation of the acting player.
    Proliferate,
    /// `exert PERMANENT` (CR 701.43): the exerted permanent is the event's
    /// `permanent` object.
    Exert,
    /// `complete a dungeon` (CR 309.7): the acting player completed one.
    CompleteDungeon,
    /// `STACK-OBJECT counters a SPELL` (CR 701.6): a spell or ability of the
    /// acting player countered a spell; the countered spell is the event's
    /// card object and the countering object its cause.
    CounterSpell,
    /// `STACK-OBJECT destroys a PERMANENT` (CR 701.8): a spell or ability
    /// of the acting player destroyed a permanent; the permanent is the
    /// event's card object and the destroying object its cause.
    DestroyPermanent,
    /// `become(s) the monarch` (CR 724.1): the player became the monarch.
    BecomeMonarch,
    /// `search(es) their library` (CR 701.23): the player searched their own
    /// library.
    SearchLibrary,
    /// `copy|copies a SPELL` (CR 707.10): the player put a copy of a spell
    /// onto the stack; the copied spell is the event's card object.
    CopySpell,
    /// `get(s) one or more {E}` (CR 107.14, 122.1): one instruction gave the
    /// player at least one energy counter.
    GetEnergy,
    /// `the Ring tempts PLAYER` (CR 701.54a): the tempted player is the
    /// event's player; the Ring is the grammatical subject.
    RingTempted,
    /// `mill(s) CARD` (CR 701.17): cards the player put into their
    /// graveyard from their library by milling; the milled card is the
    /// event's card object.
    MillCard,
    /// `lose(s) the game` (CR 104.3): the player left the game by losing.
    LoseGame,
    /// `shuffle(s) their library` (CR 701.24): the player shuffled their own
    /// library.
    ShuffleLibrary,
    /// `open(s) an Attraction` (CR 701.51c): one Attraction put onto the
    /// battlefield by opening it.
    OpenAttraction,
    /// `roll(s) to visit your Attractions` (CR 701.52a): one roll to visit.
    RollToVisitAttractions,
    /// `visit(s) an Attraction` (CR 701.52a): one Attraction the player
    /// controls whose lit number the roll to visit equals.
    VisitAttraction,
    /// `claim(s) the prize of an Attraction` (CR 702.159b).
    ClaimAttractionPrize,
    /// `crank(s) CONTRAPTION` (Unstable Contraptions, `contraption.rs`): one
    /// Contraption the player cranked; the cranked Contraption is the
    /// event's `permanent` object (`this Contraption` is the source).
    CrankContraption,
    /// `assemble(s) a Contraption` (Unstable Contraptions): one Contraption
    /// the player put onto one of their sprockets by assembling it.
    AssembleContraption,
}

/// The die results a roll event observes (CR 706.2). Both bounds inclusive;
/// `batch` reads `one or more dice`: one occurrence per roll instruction
/// (CR 603.2c) rather than one per die.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DieRollFilter {
    pub minimum: Option<i64>,
    pub maximum: Option<i64>,
    pub batch: bool,
}

impl PlayerEventAction {
    /// Base and third-person verb forms followed by the fixed complement.
    /// The lexicon lemma of a verb with a fixed complement, then the
    /// complement (`draw(s) a card`, `attack(s)`). The verb surface agreeing
    /// with the actor is lexicon data, never a phrase of this table.
    fn lemma_frame(self) -> Option<(VerbLemma, &'static [&'static str])> {
        match self {
            Self::DrawCard => Some((VerbLemma::Draw, &["a", "card"])),
            Self::Attack => Some((VerbLemma::Attack, &[])),
            Self::PlayLand => Some((VerbLemma::Play, &["a", "land"])),
            _ => None,
        }
    }

    /// The fixed phrase of a verb without a lexicon lemma (`face(s) a
    /// dilemma`, a named mechanic action). `unlock` names a Room's special
    /// action (CR 709.5) only; it has no general effect lemma.
    fn fixed_phrase(self, third_person: bool) -> Option<&'static [&'static str]> {
        Some(match (self, third_person) {
            (Self::PayLife, false) => &["pay", "life"],
            (Self::PayLife, true) => &["pays", "life"],
            (Self::FaceDilemma, false) => &["face", "a", "dilemma"],
            (Self::FaceDilemma, true) => &["faces", "a", "dilemma"],
            (Self::UnlockSourceDoor, false) => &["unlock", "this", "door"],
            (Self::UnlockSourceDoor, true) => &["unlocks", "this", "door"],
            (Self::FullyUnlockRoom, false) => &["fully", "unlock", "a", "room"],
            (Self::FullyUnlockRoom, true) => &["fully", "unlocks", "a", "room"],
            _ => return None,
        })
    }

    /// The runtime records the acting player of each occurrence as the
    /// triggering player, so `that player` can name them in the body. The
    /// mana-ability observer records the controller of the tapped permanent,
    /// the player who activated its mana ability (CR 602.2).
    pub(in crate::oracle::canonical) fn records_acting_player(self) -> bool {
        matches!(
            self,
            Self::LoseLife
                | Self::PayLife
                | Self::DrawCard
                | Self::DiscardCard
                | Self::CycleCard
                | Self::NamedAction(_)
                | Self::TapForMana
                | Self::PlayLand
                | Self::CommitCrime
                | Self::RollDie(_)
                | Self::FlipCoin { .. }
                | Self::Clash { .. }
                | Self::Proliferate
                | Self::Exert
                | Self::ActivateAbility(_)
                | Self::BeDealtDamage(_)
                | Self::DestroyPermanent
                | Self::BecomeMonarch
                | Self::SearchLibrary
                | Self::GetEnergy
                | Self::RingTempted
                | Self::MillCard
                | Self::LoseGame
                | Self::ShuffleLibrary
                | Self::OpenAttraction
                | Self::RollToVisitAttractions
                | Self::VisitAttraction
                | Self::ClaimAttractionPrize
                | Self::CrankContraption
                | Self::AssembleContraption
        )
    }

    /// Verbs that take the shared card object.
    pub(in crate::oracle::canonical) fn takes_card_object(self) -> bool {
        matches!(self, Self::DiscardCard | Self::CycleCard)
    }
}

const FIXED_PLAYER_EVENT_ACTIONS: [PlayerEventAction; 7] = [
    PlayerEventAction::PayLife,
    PlayerEventAction::DrawCard,
    PlayerEventAction::Attack,
    PlayerEventAction::FaceDilemma,
    PlayerEventAction::PlayLand,
    PlayerEventAction::UnlockSourceDoor,
    PlayerEventAction::FullyUnlockRoom,
];

/// The card a player discards or cycles. `another` excludes the ability source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerEventCardObject {
    pub query: ObjectQueryNode,
    pub exclude_source: bool,
    /// How many cards one occurrence names (CR 603.2c).
    pub selection: PlayerEventCardSelection,
    /// The spell or ability that caused the action (`a spell or ability an
    /// opponent controls causes you to discard this card`, CR 701.9): an
    /// attribute of the occurrence the observer matches. `None` is any cause.
    pub cause: Option<super::TargetingStackSelectorNode>,
    /// The written zone of the object (`an ability of a creature on the
    /// battlefield`, CR 602.2): an attribute the observer matches on the
    /// zone the object was in. `None` names no zone.
    pub zone: Option<super::CardZoneName>,
}

impl PlayerEventCardObject {
    /// The ability's own card is the object (`this card`).
    pub(in crate::oracle::canonical) fn is_source_card(&self) -> bool {
        self.selection == PlayerEventCardSelection::Source
    }

    /// One occurrence per action of `one or more` cards.
    pub(in crate::oracle::canonical) fn is_batch(&self) -> bool {
        self.selection == PlayerEventCardSelection::OneOrMore
    }
}

/// The cardinality of the card object of one player-action occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerEventCardSelection {
    /// `a CARD`: one occurrence per matching card.
    One,
    /// `one or more CARDS`: one occurrence per action of the player that
    /// moved at least one matching card (one instruction, one cost), with
    /// the matching cards' number as the event's object count.
    OneOrMore,
    /// `this card` / the source's name: the ability's own card is the
    /// object, observed from where the action put it (CR 113.6).
    Source,
}

/// Third-person singular of a base verb (`scry` -> `scries`).
fn third_person_form(base: &str) -> String {
    match base.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'i', 'o', 'u']) => format!("{stem}ies"),
        _ => format!("{base}s"),
    }
}

/// A verb whose catalog entry is a keyword action publishing one completed
/// named action. The form must agree with the actor.
fn named_action_at(cursor: &OracleTokenCursor<'_>, third_person: bool) -> Option<&'static str> {
    let raw = cursor.peek()?.to_ascii_lowercase();
    let entry = lookup_exact_lexeme(&raw)?;
    let registration = lookup_registry(&entry.canonical_id)?;
    if registration.semantics.signal.policy != AbilitySignalPolicy::AfterActionCompletes {
        return None;
    }
    let action_id = registration.semantics.signal.action_id.as_deref()?;
    // A keyword ability named by a gerund publishes the verb it derives from
    // (`firebending`: `whenever you firebend`, CR 702.189b).
    let canonical = entry.canonical_id.as_str();
    let base = match registration.category {
        AbilityCategory::KeywordAbility => canonical.strip_suffix("ing").unwrap_or(canonical),
        _ => canonical,
    };
    let expected = if third_person {
        third_person_form(base)
    } else {
        base.to_string()
    };
    (raw == expected).then_some(action_id)
}

/// One verb of a union: an object verb of the lexicon (`discard`, `cycle`,
/// in the actor's agreement through the shared clause) or a named keyword
/// action, never a fixed phrase (whose complement is part of the verb).
fn recognize_union_verb(
    cursor: &mut OracleTokenCursor<'_>,
    third_person: bool,
) -> Option<PlayerEventAction> {
    let agreement = if third_person {
        VerbAgreement::ThirdPersonSingular
    } else {
        VerbAgreement::Base
    };
    let mut trial = cursor.clone();
    if let Ok(Some((lemma, _))) = recognize_operand_verb(
        &mut trial,
        agreement,
        &[VerbLemma::Discard, VerbLemma::Cycle],
        &[ArgumentFrame::ObjectSelection],
    ) {
        *cursor = trial;
        return Some(match lemma {
            VerbLemma::Cycle => PlayerEventAction::CycleCard,
            _ => PlayerEventAction::DiscardCard,
        });
    }
    let action = named_action_at(cursor, third_person).map(PlayerEventAction::NamedAction)?;
    let raw = cursor.peek()?.to_string();
    cursor.consume(&raw).ok()?;
    Some(action)
}

/// The width of the separator before another verb of a union: `or`, `, or`,
/// or the comma of a serial list (`you waterbend, earthbend, firebend, or
/// airbend`). A comma belongs to the list only when a union verb and another
/// list separator follow it: the comma that ends the event never does.
fn union_separator_width(cursor: &OracleTokenCursor<'_>, third_person: bool) -> Option<usize> {
    if word_at(cursor, 0, "or") {
        return Some(1);
    }
    if !word_at(cursor, 0, ",") {
        return None;
    }
    let width = 1 + usize::from(word_at(cursor, 1, "or"));
    let mut trial = cursor.clone();
    for _ in 0..width {
        consume_verb_word(&mut trial).ok()?;
    }
    recognize_union_verb(&mut trial, third_person)?;
    (width == 2 || union_separator_width(&trial, third_person).is_some()).then_some(width)
}

/// `this card` or the source's printed name at the cursor (a lexical probe).
fn source_card_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (word_at(cursor, 0, "this") && word_at(cursor, 1, "card"))
        || super::current_source_name_at(cursor)
}

/// The card object of a player action:
///
/// ```text
/// CardObject := ("a" | "an" | "another") CardQuery     -- one per card
///             | "one" "or" "more" CardCollection       -- one per action
///             | "this card" | SOURCE-NAME              -- the source card
/// ```
///
/// The query is the shared object query (singular) or collection (plural);
/// the cardinality is a separate attribute of the occurrence.
fn recognize_card_object(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerEventCardObject> {
    cursor.enter("event.player.card-determiner");
    if source_card_starts(cursor) {
        cursor.enter("event.player.card-source");
        let names = cursor.source_names().to_vec();
        super::recognize_source_reference(cursor, &names, None)?;
        return Ok(PlayerEventCardObject {
            zone: None,
            query: ObjectQueryNode {
                predicate: super::ObjectPredicate::ObjectKind(ObjectKind::Card),
                controller: None,
                exclude_source: false,
            },
            exclude_source: false,
            selection: PlayerEventCardSelection::Source,
            cause: None,
        });
    }
    if word_at(cursor, 0, "one") && word_at(cursor, 1, "or") && word_at(cursor, 2, "more") {
        cursor.enter("event.player.card-batch");
        cursor.consume_phrase(&["one", "or", "more"])?;
        let query = super::recognize_object_collection(cursor)?;
        cursor.enter("event.player.card-domain");
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Card)
                && query.predicate.has_nominal_head()
                && query.controller.is_none(),
            "a card collection with a nominal head and no controller relation",
        )?;
        let exclude_source = query.exclude_source;
        return Ok(PlayerEventCardObject {
            zone: None,
            query,
            exclude_source,
            selection: PlayerEventCardSelection::OneOrMore,
            cause: None,
        });
    }
    let head = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .filter(|raw| ["a", "an", "another"].contains(&raw.as_str()))
        .ok_or_else(|| {
            cursor.fail("`a`, `an`, `another`, `one or more` or `this card` before the card")
        })?;
    cursor.consume(&head)?;
    cursor.enter("event.player.card-query");
    let query = recognize_object_query(cursor)?;
    cursor.enter("event.player.card-domain");
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Card)
            && query.predicate.has_nominal_head()
            && query.controller.is_none(),
        "a card query with a nominal head and no controller relation",
    )?;
    Ok(PlayerEventCardObject {
        zone: None,
        query,
        exclude_source: head == "another",
        selection: PlayerEventCardSelection::One,
        cause: None,
    })
}

/// The passive of a player card action whose agent is unstated (CR
/// 701.17): `one or more nonland cards are milled`, `a creature card is
/// milled`. The card object is the shared card object; the auxiliary agrees
/// with its cardinality; the agent is any player, the same occurrence as
/// `a player mills CARD`. `None` (nothing consumed) unless the card object
/// is followed by the passive auxiliary and the participle of a card
/// action lemma this reader types.
fn recognize_passive_card_action(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<LocalTriggerEventNode>> {
    let mut trial = cursor.clone();
    let Ok(card) = recognize_card_object(&mut trial) else {
        return Ok(None);
    };
    let auxiliary = if card.is_batch() { "are" } else { "is" };
    if !(word_at(&trial, 0, auxiliary)
        && trial
            .peek_ahead(1)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Mill, super::VerbForm::PastParticiple)))
    {
        return Ok(None);
    }
    *cursor = trial;
    cursor.enter("event.player.passive-mill");
    // The ability's own card is never milled by its own observer, as in
    // the active form.
    cursor.require(
        !card.is_source_card(),
        "a milled card other than the ability source",
    )?;
    cursor.consume(auxiliary)?;
    consume_verb_word(cursor)?;
    cursor.enter("event.player.complete");
    Ok(Some(LocalTriggerEventNode::PlayerEvent {
        actor: EventActorScope::AnyPlayer,
        actions: vec![PlayerEventAction::MillCard],
        one_or_more: false,
        card: Some(card),
        permanent: None,
        first_time_each_turn: false,
    }))
}

/// Recognizes `ACTOR VERB…` after the trigger word. The actor comes from the
/// shared event-actor reader; every verb must agree with it (`you discard`,
/// `an opponent discards`). The enclosing envelope owns the comma and body.
pub(in crate::oracle::canonical) fn recognize_player_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalTriggerEventNode> {
    if let Some(event) = recognize_player_received_damage(cursor)? {
        return Ok(event);
    }
    // `the Ring tempts PLAYER` (CR 701.54a): the shared temptation clause
    // of the effect language, whose object is the event's player.
    if super::ring_temptation_starts(cursor) {
        cursor.enter("event.player.ring-temptation");
        let actor = super::recognize_ring_temptation_event(cursor)?;
        return Ok(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions: vec![PlayerEventAction::RingTempted],
            one_or_more: false,
            card: None,
            permanent: None,
            first_time_each_turn: false,
        });
    }
    if let Some(event) = recognize_passive_card_action(cursor)? {
        return Ok(event);
    }
    cursor.enter("event.player.actor");
    let plural = try_recognize_plural_event_actor_scope(cursor)?;
    let one_or_more = plural.is_some();
    let actor = match plural {
        Some(actor) => actor,
        None => try_recognize_event_actor_scope(cursor)?
            .ok_or_else(|| cursor.fail("a player event actor"))?,
    };
    recognize_player_event_predicate(cursor, actor, one_or_more)
}

/// The verb frame of a player event after its actor: read after the
/// written actor, or after `or` with the actor of the previous occurrence
/// (`you play a land or discard a card`, CR 603.2), whose agreement the
/// verbs keep.
pub(in crate::oracle::canonical) fn recognize_player_event_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    one_or_more: bool,
) -> MachineResult<LocalTriggerEventNode> {
    let third_person = actor != EventActorScope::Controller && !one_or_more;
    cursor.enter("event.player.action");
    // `gain(s) life` / `lose(s) life`: the shared life clause with the actor
    // as its supplied subject; the pattern has no amount.
    let life_agreement = if third_person {
        VerbAgreement::ThirdPersonSingular
    } else {
        VerbAgreement::Base
    };
    let life_frame = ClauseFrame {
        subject: ClauseSubjectPolicy::Supplied(life_agreement),
        modality: ClauseModality::Indicative,
        tense: ClauseTense::Present,
        voice: Voice::Active,
        arguments: vec![ClauseArguments::Life(ClauseAmountPolicy::Absent)],
        lemmas: LIFE_LEMMAS,
    };
    // `gain or lose life` / `lose or gain life` (CR 119.3, 119.10): two
    // life-total verbs sharing the actor and the object `life`; the union
    // selects one occurrence of either event, as `discard or cycle` does.
    if let Some(actions) = recognize_life_change_union(cursor, life_agreement)? {
        return Ok(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions,
            one_or_more,
            card: None,
            permanent: None,
            first_time_each_turn: false,
        });
    }
    if let Some(clause) = recognize_clause(cursor, &life_frame).into_result()? {
        let ClauseAction::LifeTotalChange { direction, .. } = clause.action else {
            return Err(cursor.fail("a life-total change"));
        };
        return Ok(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions: vec![match direction {
                TargetPlayerLifeAction::Gain => PlayerEventAction::GainLife,
                TargetPlayerLifeAction::Lose => PlayerEventAction::LoseLife,
            }],
            one_or_more,
            card: None,
            permanent: None,
            first_time_each_turn: false,
        });
    }
    // `is|are dealt [combat|noncombat] damage`: the passive damage clause
    // with the actor as its supplied subject (the recipient).
    let damage_frame = supplied_damage_frame(
        life_agreement,
        Voice::Passive,
        ClauseModality::Indicative,
        DamageArguments::PassiveKind,
    );
    if let Some(arguments) = recognize_supplied_damage_clause(cursor, &damage_frame)? {
        let DamageClauseArguments::Kind(kind) = arguments else {
            return Err(cursor.fail("the kind of damage a player is dealt"));
        };
        return Ok(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions: vec![PlayerEventAction::BeDealtDamage(kind)],
            one_or_more,
            card: None,
            permanent: None,
            first_time_each_turn: false,
        });
    }
    // Action verbs with their own operand frames: an activated ability, a
    // permanent tapped for mana, a crime. Each is a lexicon lemma in the
    // actor's agreement.
    if let Some(event) = recognize_player_action_frame(cursor, actor, life_agreement, one_or_more)?
    {
        return Ok(event);
    }
    // Lexicon lemmas whose complement selects the observed player action
    // (`become the monarch`, `search their library`, `copy a SPELL`, `get
    // one or more {E}`).
    if let Some(event) =
        recognize_lexicon_player_action(cursor, actor, life_agreement, one_or_more)?
    {
        return Ok(event);
    }
    for action in FIXED_PLAYER_EVENT_ACTIONS {
        let matched = if let Some((lemma, complement)) = action.lemma_frame() {
            let complete = lemma_form_at(cursor, lemma, life_agreement)
                && complement.iter().enumerate().all(|(offset, word)| {
                    cursor
                        .peek_ahead(offset + 1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                });
            if complete {
                consume_verb_word(cursor)?;
                cursor.consume_phrase(complement)?;
            }
            complete
        } else {
            let phrase = action.fixed_phrase(third_person).expect("fixed phrase");
            let complete = (0..phrase.len()).all(|offset| {
                cursor
                    .peek_ahead(offset)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(phrase[offset]))
            });
            if complete {
                cursor.consume_phrase(phrase)?;
            }
            complete
        };
        if matched {
            return Ok(LocalTriggerEventNode::PlayerEvent {
                actor,
                actions: vec![action],
                one_or_more,
                card: None,
                permanent: None,
                first_time_each_turn: false,
            });
        }
    }
    let first = recognize_union_verb(cursor, third_person).ok_or_else(|| {
        // The owner of this failure names the lemma the lexicon reads (or
        // the unknown word), never a closed list of expected verbs.
        cursor.enter("event.player.verb");
        cursor.fail("a player-event frame of this verb agreeing with its actor")
    })?;
    let mut actions = vec![first];
    while let Some(separators) = union_separator_width(cursor, third_person) {
        cursor.enter("event.player.union");
        for _ in 0..separators {
            consume_verb_word(cursor)?;
        }
        let next = recognize_union_verb(cursor, third_person).ok_or_else(|| {
            cursor.fail("another player-event verb sharing the actor and its object")
        })?;
        cursor.enter("event.player.union-distinct");
        cursor.require(!actions.contains(&next), "a distinct event in the union")?;
        cursor.require(
            next.takes_card_object() == first.takes_card_object(),
            "union verbs that agree on taking the shared card object",
        )?;
        actions.push(next);
    }
    let card = if first.takes_card_object() {
        // `you cycle this card` is the source-cycled event (CR 702.29),
        // which functions while the card is cycled from the hand.
        cursor.enter("event.player.cycled-source");
        cursor.require(
            !(actions.contains(&PlayerEventAction::CycleCard) && source_card_starts(cursor)),
            "a cycled card other than the source (the source-cycled event reads it)",
        )?;
        Some(recognize_card_object(cursor)?)
    } else {
        None
    };
    cursor.enter("event.player.complete");
    Ok(LocalTriggerEventNode::PlayerEvent {
        actor,
        actions,
        one_or_more,
        card,
        permanent: None,
        first_time_each_turn: false,
    })
}

/// Reads `STACK-OBJECT causes PLAYER to VERB CARD` (CR 701.9, 609.7): the
/// player action an effect of a spell or ability made that player perform.
/// The causing spell or ability is the shared targeting-stack selector
/// (`a spell or ability an opponent controls`); the performer is the shared
/// event actor; the action is a card verb of the player-event union read in
/// the bare infinitive, with the shared card object. The cause is an
/// attribute of the same occurrence, matched by the observer.
pub(in crate::oracle::canonical) fn recognize_caused_player_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalTriggerEventNode> {
    cursor.enter("event.caused-action.cause");
    let cause = super::recognize_targeting_stack_selector(cursor)?;
    cursor.enter("event.caused-action.verb");
    cursor.consume("causes")?;
    cursor.enter("event.caused-action.performer");
    let actor = try_recognize_event_actor_scope(cursor)?
        .ok_or_else(|| cursor.fail("the player the spell or ability causes to act"))?;
    cursor.enter("event.caused-action.infinitive");
    cursor.consume("to")?;
    let action = recognize_union_verb(cursor, false)
        .filter(|action| action.takes_card_object())
        .ok_or_else(|| cursor.fail("a card action the caused player performs (`discard`)"))?;
    let mut card = recognize_card_object(cursor)?;
    card.cause = Some(cause);
    cursor.enter("event.caused-action.complete");
    Ok(LocalTriggerEventNode::PlayerEvent {
        actor,
        actions: vec![action],
        one_or_more: false,
        card: Some(card),
        permanent: None,
        first_time_each_turn: false,
    })
}

/// Reads `STACK-OBJECT counters a SPELL` (CR 701.6): a spell or ability
/// countering a spell. The countering object is the shared targeting-stack
/// selector (`a spell or ability you control`), whose controller relation is
/// the acting player; the countered spell is the shared object query in the
/// spell domain. The countering object is the cause of the occurrence.
pub(in crate::oracle::canonical) fn recognize_stack_object_counter_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalTriggerEventNode> {
    cursor.enter("event.counter.countering-object");
    let cause = super::recognize_targeting_stack_selector(cursor)?;
    cursor.enter("event.counter.verb");
    consume_lemma(
        cursor,
        VerbLemma::Counter,
        VerbAgreement::ThirdPersonSingular,
    )?;
    cursor.enter("event.counter.countered-article");
    let article = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .filter(|raw| raw == "a" || raw == "an")
        .ok_or_else(|| cursor.fail("`a` or `an` before the countered spell"))?;
    cursor.consume(&article)?;
    cursor.enter("event.counter.countered-spell");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.predicate.is_in_domain(ObjectKind::Spell) && query.controller.is_none(),
        "a countered spell query without a controller relation",
    )?;
    let actor = match cause.controller {
        None => EventActorScope::AnyPlayer,
        Some(super::ObjectControllerScope::AbilityController) => EventActorScope::Controller,
        Some(super::ObjectControllerScope::OpponentOfAbilityController) => {
            EventActorScope::Opponent
        }
        Some(_) => return Err(cursor.fail("a player relation of the countering object")),
    };
    cursor.enter("event.counter.complete");
    Ok(LocalTriggerEventNode::PlayerEvent {
        actor,
        actions: vec![PlayerEventAction::CounterSpell],
        one_or_more: false,
        card: Some(PlayerEventCardObject {
            zone: None,
            query,
            exclude_source: false,
            selection: PlayerEventCardSelection::One,
            cause: Some(cause),
        }),
        permanent: None,
        first_time_each_turn: false,
    })
}

/// Reads `STACK-OBJECT destroys a PERMANENT you control` (CR 701.8): a
/// spell or ability of an opponent destroying a permanent of the ability's
/// controller, the occurrence the destruction service records. The
/// destroying object is the shared targeting-stack selector and the cause
/// of the occurrence; its controller is the acting player.
pub(in crate::oracle::canonical) fn recognize_stack_object_destruction_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LocalTriggerEventNode> {
    cursor.enter("event.destroy.destroying-object");
    let cause = super::recognize_targeting_stack_selector(cursor)?;
    cursor.enter("event.destroy.verb");
    consume_lemma(
        cursor,
        VerbLemma::Destroy,
        VerbAgreement::ThirdPersonSingular,
    )?;
    cursor.enter("event.destroy.destroyed-article");
    let article = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .filter(|raw| raw == "a" || raw == "an")
        .ok_or_else(|| cursor.fail("`a` or `an` before the destroyed permanent"))?;
    cursor.consume(&article)?;
    cursor.enter("event.destroy.destroyed-permanent");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.denotes_battlefield_permanents()
            && query.controller == Some(super::ObjectControllerScope::AbilityController)
            && !query.exclude_source,
        "one permanent you control",
    )?;
    cursor.enter("event.destroy.actor");
    cursor.require(
        cause.controller == Some(super::ObjectControllerScope::OpponentOfAbilityController),
        "a spell or ability an opponent controls",
    )?;
    cursor.enter("event.destroy.complete");
    Ok(LocalTriggerEventNode::PlayerEvent {
        actor: EventActorScope::Opponent,
        actions: vec![PlayerEventAction::DestroyPermanent],
        one_or_more: false,
        card: Some(PlayerEventCardObject {
            zone: None,
            query,
            exclude_source: false,
            selection: PlayerEventCardSelection::One,
            cause: Some(cause),
        }),
        permanent: None,
        first_time_each_turn: false,
    })
}

/// The received-damage event of one player (CR 120.3) written with the
/// player in a contracted or prepositional slot, the same occurrence as
/// `PLAYER is dealt [KIND] damage`:
///
/// ```text
/// "you're" "dealt" [KIND] "damage"           -- the copula fused to `you`
/// [KIND] "damage" "is" "dealt" "to" PLAYER   -- the damage as subject
/// ```
///
/// The damage kind is the shared dealt-damage complement; PLAYER is the
/// shared event actor, one player (a recipient union is an explicit
/// failure). `None` when neither form starts (nothing consumed).
fn recognize_player_received_damage(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<LocalTriggerEventNode>> {
    let received = |actor, kind| LocalTriggerEventNode::PlayerEvent {
        actor,
        actions: vec![PlayerEventAction::BeDealtDamage(kind)],
        one_or_more: false,
        card: None,
        permanent: None,
        first_time_each_turn: false,
    };
    let contracted = cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("you're") || raw.eq_ignore_ascii_case("you’re")
    });
    if contracted
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Deal, super::VerbForm::PastParticiple))
    {
        cursor.enter("event.player.received-damage.contracted");
        consume_verb_word(cursor)?;
        consume_verb_word(cursor)?;
        let kind = super::recognize_dealt_damage_complement(cursor)?;
        return Ok(Some(received(EventActorScope::Controller, kind)));
    }
    // `[combat|noncombat] damage is dealt to PLAYER`: a lexical probe of the
    // passive with the damage as subject before anything is consumed.
    let theme_length = usize::from(cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("combat") || raw.eq_ignore_ascii_case("noncombat")
    }));
    let passive = word_at(cursor, theme_length, "damage")
        && word_at(cursor, theme_length + 1, "is")
        && cursor
            .peek_ahead(theme_length + 2)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Deal, super::VerbForm::PastParticiple))
        && word_at(cursor, theme_length + 3, "to");
    if !passive {
        return Ok(None);
    }
    cursor.enter("event.player.received-damage.theme");
    let kind = super::recognize_damage_theme(cursor)?;
    cursor.enter("event.player.received-damage.passive");
    cursor.consume("is")?;
    consume_verb_word(cursor)?;
    cursor.consume("to")?;
    cursor.enter("event.player.received-damage.recipient");
    let actor = try_recognize_event_actor_scope(cursor)?
        .ok_or_else(|| cursor.fail("the player the damage is dealt to"))?;
    cursor.enter("event.player.received-damage.single-recipient");
    cursor.require(
        !word_at(cursor, 0, "or") && !word_at(cursor, 0, "and/or"),
        "one player recipient (a recipient union is not one player's damage)",
    )?;
    Ok(Some(received(actor, kind)))
}

/// The surface at the cursor is `lemma` in `agreement` (lexicon data).
fn lemma_form_at(
    cursor: &OracleTokenCursor<'_>,
    lemma: VerbLemma,
    agreement: VerbAgreement,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, lemma, agreement.form()))
}

/// `gain or lose life` | `lose or gain life` (CR 119.3, 119.10): the two
/// life-total lemmas, each in the actor's agreement, coordinated before
/// their shared object `life`. `None` (nothing consumed) unless both lemmas
/// and `life` are written; a single verb is the shared life clause.
fn recognize_life_change_union(
    cursor: &mut OracleTokenCursor<'_>,
    agreement: VerbAgreement,
) -> MachineResult<Option<Vec<PlayerEventAction>>> {
    let action_at = |offset: usize| {
        let raw = cursor.peek_ahead(offset)?;
        if is_verb_form(raw, VerbLemma::Gain, agreement.form()) {
            Some(PlayerEventAction::GainLife)
        } else if is_verb_form(raw, VerbLemma::Lose, agreement.form()) {
            Some(PlayerEventAction::LoseLife)
        } else {
            None
        }
    };
    let (Some(first), Some(second)) = (action_at(0), action_at(2)) else {
        return Ok(None);
    };
    if first == second || !word_at(cursor, 1, "or") || !word_at(cursor, 3, "life") {
        return Ok(None);
    }
    cursor.enter("event.player.life-union");
    consume_verb_word(cursor)?;
    cursor.consume("or")?;
    consume_verb_word(cursor)?;
    cursor.consume("life")?;
    cursor.enter("event.player.complete");
    Ok(Some(vec![first, second]))
}

fn consume_verb_word(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .map(str::to_string)
        .ok_or_else(|| cursor.fail("an event verb"))?;
    cursor.consume(&raw)
}

/// `activate(s) ABILITY`, `tap(s) PERMANENT for mana` and `commit(s) a
/// crime`: player-action verbs whose operand frame is not a card object.
/// `None` when no such lemma is at the cursor (nothing consumed).
fn recognize_player_action_frame(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    agreement: VerbAgreement,
    one_or_more: bool,
) -> MachineResult<Option<LocalTriggerEventNode>> {
    let event = |actions: Vec<PlayerEventAction>, permanent: Option<PlayerEventCardObject>| {
        LocalTriggerEventNode::PlayerEvent {
            actor,
            actions,
            one_or_more,
            card: None,
            permanent,
            first_time_each_turn: false,
        }
    };
    if lemma_form_at(cursor, VerbLemma::Activate, agreement) {
        cursor.enter("event.player.activate");
        consume_verb_word(cursor)?;
        let (kind, source) = recognize_activated_ability_query(cursor)?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(
            vec![PlayerEventAction::ActivateAbility(kind)],
            source,
        )));
    }
    if lemma_form_at(cursor, VerbLemma::Tap, agreement) {
        cursor.enter("event.player.tap-for-mana");
        consume_verb_word(cursor)?;
        // `you tap this land for mana`: the ability source is the tapped
        // permanent (CR 106.12), named by the shared source reference.
        let tapped = if word_at(cursor, 0, "this") || super::current_source_name_at(cursor) {
            cursor.enter("event.player.tap-for-mana.source");
            let names = cursor.source_names().to_vec();
            super::recognize_source_reference(cursor, &names, None)?;
            PlayerEventCardObject {
                zone: None,
                query: ObjectQueryNode {
                    predicate: super::ObjectPredicate::ObjectKind(ObjectKind::Permanent),
                    controller: None,
                    exclude_source: false,
                },
                exclude_source: false,
                selection: PlayerEventCardSelection::Source,
                cause: None,
            }
        } else {
            let (query, exclude_source) = super::recognize_permanent_event_object(
                cursor,
                "event.player.tap-for-mana.object-head",
                "event.player.tap-for-mana.object-domain",
                "event.player.tap-for-mana.object-controller",
            )?;
            PlayerEventCardObject {
                zone: None,
                query,
                exclude_source,
                selection: PlayerEventCardSelection::One,
                cause: None,
            }
        };
        cursor.enter("event.player.tap-for-mana.purpose");
        cursor.consume_phrase(&["for", "mana"])?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(
            vec![PlayerEventAction::TapForMana],
            Some(tapped),
        )));
    }
    if lemma_form_at(cursor, VerbLemma::Commit, agreement) {
        cursor.enter("event.player.commit");
        consume_verb_word(cursor)?;
        cursor.enter("event.player.commit.object");
        cursor.consume_phrase(&["a", "crime"])?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![PlayerEventAction::CommitCrime], None)));
    }
    // The Attraction keyword actions (CR 701.51, 701.52, 702.159); `roll to
    // visit` is read before the die-roll complement of the same lemma.
    if let Some(action) = recognize_attraction_event_verb(cursor, actor, agreement, one_or_more)? {
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![action], None)));
    }
    // The Contraption keyword actions (`contraption.rs`): `crank(s)
    // CONTRAPTION` with the cranked Contraption as the event's permanent,
    // `assemble(s) a Contraption`.
    if let Some((action, permanent)) = super::recognize_contraption_event_verb(cursor, agreement)? {
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![action], permanent)));
    }
    // Random and contested outcomes of the acting player (CR 701.30, 705,
    // 706): each verb is a lexicon lemma with its own complement.
    if let Some(action) = recognize_outcome_verb(cursor, agreement)? {
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![action], None)));
    }
    // `exert(s) PERMANENT` (CR 701.43): the exerted permanent is read by the
    // shared permanent-event object, as for `tap(s) PERMANENT for mana`.
    if lemma_form_at(cursor, VerbLemma::Exert, agreement) {
        cursor.enter("event.player.exert");
        consume_verb_word(cursor)?;
        let (query, exclude_source) = super::recognize_permanent_event_object(
            cursor,
            "event.player.exert.object-head",
            "event.player.exert.object-domain",
            "event.player.exert.object-controller",
        )?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(
            vec![PlayerEventAction::Exert],
            Some(PlayerEventCardObject {
                zone: None,
                query,
                exclude_source,
                selection: PlayerEventCardSelection::One,
                cause: None,
            }),
        )));
    }
    // Keyword actions without a general effect lemma (CR 701.34 proliferate,
    // CR 309.7 completing a dungeon): the surface agrees with the actor.
    if keyword_surface_at(cursor, "proliferate", agreement) {
        cursor.enter("event.player.proliferate");
        consume_verb_word(cursor)?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![PlayerEventAction::Proliferate], None)));
    }
    if keyword_surface_at(cursor, "complete", agreement) {
        cursor.enter("event.player.complete-dungeon");
        consume_verb_word(cursor)?;
        cursor.consume_phrase(&["a", "dungeon"])?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![PlayerEventAction::CompleteDungeon], None)));
    }
    // `mill(s) CARD` (CR 701.17): the milled card is the shared card object
    // (`a nonland card`, `one or more creature cards`); the source card is
    // never milled by its own observer.
    if lemma_form_at(cursor, VerbLemma::Mill, agreement) {
        cursor.enter("event.player.mill");
        consume_verb_word(cursor)?;
        cursor.enter("event.player.mill.card");
        cursor.require(
            !source_card_starts(cursor),
            "a milled card other than the ability source",
        )?;
        let card = recognize_card_object(cursor)?;
        cursor.enter("event.player.complete");
        return Ok(Some(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions: vec![PlayerEventAction::MillCard],
            one_or_more,
            card: Some(card),
            permanent: None,
            first_time_each_turn: false,
        }));
    }
    // `expend N` (CR 701.58) is a keyword action without a general effect
    // lemma: its surface agrees with the actor and takes a fixed ordinal.
    let expend = match agreement {
        VerbAgreement::Base => "expend",
        VerbAgreement::ThirdPersonSingular => "expends",
    };
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expend))
    {
        cursor.enter("event.player.expend");
        consume_verb_word(cursor)?;
        cursor.enter("event.player.expend.amount");
        let super::NumericAtom::Integer(amount) = super::recognize_numeric_atom(cursor)? else {
            return Err(cursor.fail("a fixed amount of total mana spent on spells"));
        };
        cursor.require(amount >= 1, "a positive expend amount")?;
        cursor.enter("event.player.complete");
        return Ok(Some(event(vec![PlayerEventAction::Expend(amount)], None)));
    }
    Ok(None)
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// The lexicon lemmas a player event reads with a lemma-selected
/// complement (CR 603.2). The verb is any of their forms agreeing with the
/// actor; the complement is typed per lemma.
const LEXICON_PLAYER_ACTION_LEMMAS: [VerbLemma; 6] = [
    VerbLemma::Become,
    VerbLemma::Search,
    VerbLemma::Copy,
    VerbLemma::Get,
    VerbLemma::Lose,
    VerbLemma::Shuffle,
];

/// `ACTOR VERB COMPLEMENT` for a lexicon lemma whose complement names the
/// player action an event observes:
///
/// ```text
/// "become(s)" "the" "monarch"                          -- CR 724.1
/// "search(es)" ("your" | "their") "library"            -- CR 701.23
/// ("copy" | "copies") ("a" | "an") SPELL-QUERY         -- CR 707.10
/// "get(s)" "one" "or" "more" "{E}" [energy reminder]   -- CR 107.14
/// "lose(s)" "the" "game"                               -- CR 104.3
/// "shuffle(s)" ("your" | "their") "library"            -- CR 701.24
/// ```
///
/// `None` (nothing consumed) when no such lemma agrees with the actor or
/// when the complement that claims the lemma does not start (`become the
/// target of` belongs to the targeting frame). Once claimed, an unsupported
/// complement fails at its own state.
fn recognize_lexicon_player_action(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    agreement: VerbAgreement,
    one_or_more: bool,
) -> MachineResult<Option<LocalTriggerEventNode>> {
    let Some(lemma) = LEXICON_PLAYER_ACTION_LEMMAS
        .into_iter()
        .find(|lemma| lemma_form_at(cursor, *lemma, agreement))
    else {
        return Ok(None);
    };
    let event = |action: PlayerEventAction, card: Option<PlayerEventCardObject>| {
        LocalTriggerEventNode::PlayerEvent {
            actor,
            actions: vec![action],
            one_or_more,
            card,
            permanent: None,
            first_time_each_turn: false,
        }
    };
    match lemma {
        VerbLemma::Become => {
            if !(word_at(cursor, 1, "the") && word_at(cursor, 2, "monarch")) {
                return Ok(None);
            }
            cursor.enter("event.player.become-monarch");
            consume_verb_word(cursor)?;
            cursor.consume_phrase(&["the", "monarch"])?;
            cursor.enter("event.player.complete");
            Ok(Some(event(PlayerEventAction::BecomeMonarch, None)))
        }
        VerbLemma::Search => {
            cursor.enter("event.player.search");
            consume_verb_word(cursor)?;
            // The searched library is the searching player's own: `you
            // search your library`, `an opponent searches their library`.
            cursor.enter("event.player.search.library-owner");
            let owner = if actor == EventActorScope::Controller && !one_or_more {
                "your"
            } else {
                "their"
            };
            cursor.require(
                word_at(cursor, 0, owner) && word_at(cursor, 1, "library"),
                "the searching player's own library (`your library`, `their library`)",
            )?;
            cursor.consume_phrase(&[owner, "library"])?;
            cursor.enter("event.player.complete");
            Ok(Some(event(PlayerEventAction::SearchLibrary, None)))
        }
        VerbLemma::Copy => {
            cursor.enter("event.player.copy");
            consume_verb_word(cursor)?;
            cursor.enter("event.player.copy.article");
            let article = cursor
                .peek()
                .map(str::to_ascii_lowercase)
                .filter(|raw| raw == "a" || raw == "an")
                .ok_or_else(|| cursor.fail("`a` or `an` before the copied spell"))?;
            cursor.consume(&article)?;
            cursor.enter("event.player.copy.spell");
            let query = recognize_object_query(cursor)?;
            cursor.require(
                query.predicate.is_in_domain(ObjectKind::Spell) && query.controller.is_none(),
                "a copied spell query without a controller relation",
            )?;
            cursor.enter("event.player.complete");
            Ok(Some(event(
                PlayerEventAction::CopySpell,
                Some(PlayerEventCardObject {
                    zone: None,
                    query,
                    exclude_source: false,
                    selection: PlayerEventCardSelection::One,
                    cause: None,
                }),
            )))
        }
        VerbLemma::Get => {
            if !(word_at(cursor, 1, "one")
                && word_at(cursor, 2, "or")
                && word_at(cursor, 3, "more"))
            {
                return Ok(None);
            }
            cursor.enter("event.player.get-energy");
            consume_verb_word(cursor)?;
            cursor.consume_phrase(&["one", "or", "more"])?;
            // The shared player-counter symbol reader, restricted to the
            // energy symbol `{E}` (CR 107.14) this event observes.
            cursor.require(
                cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("{E}")),
                "the energy symbol `{E}` (no other player-counter event is observed)",
            )?;
            super::recognize_written_amount_symbol(cursor)?;
            super::recognize_uncounted_energy_reminder(cursor)?;
            cursor.enter("event.player.complete");
            Ok(Some(event(PlayerEventAction::GetEnergy, None)))
        }
        // `lose(s) life` is the shared life clause read above; only `the
        // game` claims the lemma here (`lose control of` is not read).
        VerbLemma::Lose => {
            if !(word_at(cursor, 1, "the") && word_at(cursor, 2, "game")) {
                return Ok(None);
            }
            cursor.enter("event.player.lose-game");
            consume_verb_word(cursor)?;
            cursor.consume_phrase(&["the", "game"])?;
            cursor.enter("event.player.complete");
            Ok(Some(event(PlayerEventAction::LoseGame, None)))
        }
        VerbLemma::Shuffle => {
            cursor.enter("event.player.shuffle");
            consume_verb_word(cursor)?;
            // The shuffled library is the shuffling player's own (CR
            // 701.24a): `you shuffle your library`, `an opponent shuffles
            // their library`.
            cursor.enter("event.player.shuffle.library-owner");
            let owner = if actor == EventActorScope::Controller && !one_or_more {
                "your"
            } else {
                "their"
            };
            cursor.require(
                word_at(cursor, 0, owner) && word_at(cursor, 1, "library"),
                "the shuffling player's own library (`your library`, `their library`)",
            )?;
            cursor.consume_phrase(&[owner, "library"])?;
            cursor.enter("event.player.complete");
            Ok(Some(event(PlayerEventAction::ShuffleLibrary, None)))
        }
        _ => unreachable!("every lexicon player-action lemma has a complement frame"),
    }
}

/// `open(s) an Attraction` (CR 701.51c), `roll(s) to visit your|their
/// Attractions` (CR 701.52a), `visit(s) an Attraction` (CR 701.52a: each
/// Attraction visited by one roll) and `claim(s) the prize of an
/// Attraction` (CR 702.159b). `None` when none of these surfaces is at the
/// cursor (nothing consumed); once the verb is read, another complement
/// fails explicitly.
fn recognize_attraction_event_verb(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
    agreement: VerbAgreement,
    one_or_more: bool,
) -> MachineResult<Option<PlayerEventAction>> {
    if keyword_surface_at(cursor, "roll", agreement)
        && word_at(cursor, 1, "to")
        && word_at(cursor, 2, "visit")
    {
        cursor.enter("event.player.roll-to-visit");
        consume_verb_word(cursor)?;
        cursor.consume_phrase(&["to", "visit"])?;
        // The visited Attractions are the rolling player's own.
        cursor.enter("event.player.roll-to-visit.owner");
        let owner = if actor == EventActorScope::Controller && !one_or_more {
            "your"
        } else {
            "their"
        };
        cursor.consume_phrase(&[owner, "attractions"])?;
        return Ok(Some(PlayerEventAction::RollToVisitAttractions));
    }
    let (state, complement, action): (_, &[&str], _) =
        if keyword_surface_at(cursor, "open", agreement) {
            (
                "event.player.open-attraction",
                &["an", "attraction"],
                PlayerEventAction::OpenAttraction,
            )
        } else if keyword_surface_at(cursor, "visit", agreement) {
            (
                "event.player.visit-attraction",
                &["an", "attraction"],
                PlayerEventAction::VisitAttraction,
            )
        } else if keyword_surface_at(cursor, "claim", agreement) {
            (
                "event.player.claim-prize",
                &["the", "prize", "of", "an", "attraction"],
                PlayerEventAction::ClaimAttractionPrize,
            )
        } else {
            return Ok(None);
        };
    cursor.enter(state);
    consume_verb_word(cursor)?;
    cursor.consume_phrase(complement)?;
    Ok(Some(action))
}

/// The surface of a keyword action without a lexicon lemma, in `agreement`.
fn keyword_surface_at(
    cursor: &OracleTokenCursor<'_>,
    base: &str,
    agreement: VerbAgreement,
) -> bool {
    let expected = match agreement {
        VerbAgreement::Base => base.to_string(),
        VerbAgreement::ThirdPersonSingular => third_person_form(base),
    };
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case(&expected))
}

/// `roll(s) DIE-ROLL`, `win(s)|lose(s) a coin flip`, `clash(es) [and
/// win(s)]`, `win(s) a clash`: the outcome events of CR 701.30, 705 and 706.
/// `None` when no outcome lemma is at the cursor (nothing consumed); once
/// the lemma is read, an unsupported complement fails explicitly.
fn recognize_outcome_verb(
    cursor: &mut OracleTokenCursor<'_>,
    agreement: VerbAgreement,
) -> MachineResult<Option<PlayerEventAction>> {
    if lemma_form_at(cursor, VerbLemma::Roll, agreement) {
        cursor.enter("event.player.roll");
        consume_verb_word(cursor)?;
        return recognize_die_roll(cursor).map(|filter| Some(PlayerEventAction::RollDie(filter)));
    }
    if lemma_form_at(cursor, VerbLemma::Clash, agreement) {
        cursor.enter("event.player.clash");
        consume_verb_word(cursor)?;
        // `clash and win` (CR 701.30d): the clash this player won.
        let won = word_at(cursor, 0, "and");
        if won {
            cursor.enter("event.player.clash.outcome");
            cursor.consume("and")?;
            cursor.require(
                lemma_form_at(cursor, VerbLemma::Win, agreement),
                "`win` agreeing with the clashing player",
            )?;
            consume_verb_word(cursor)?;
        }
        return Ok(Some(PlayerEventAction::Clash { won }));
    }
    let won = if lemma_form_at(cursor, VerbLemma::Win, agreement) {
        true
    } else if lemma_form_at(cursor, VerbLemma::Lose, agreement) && word_at(cursor, 1, "a") {
        false
    } else {
        return Ok(None);
    };
    cursor.enter("event.player.outcome");
    consume_verb_word(cursor)?;
    if word_at(cursor, 0, "a") && word_at(cursor, 1, "clash") {
        cursor.enter("event.player.outcome.clash");
        cursor.require(won, "a won clash (no lost-clash event is read)")?;
        cursor.consume_phrase(&["a", "clash"])?;
        return Ok(Some(PlayerEventAction::Clash { won: true }));
    }
    cursor.enter("event.player.outcome.coin-flip");
    cursor.consume_phrase(&["a", "coin", "flip"])?;
    Ok(Some(PlayerEventAction::FlipCoin { won }))
}

/// `a die` | `one or more dice` | `a N [or higher|or lower] [on a die]`
/// after `roll(s)` (CR 706.2): the result filter of the observed roll. Any
/// other die (`the planar die`, an ordinal die) or comparator fails.
fn recognize_die_roll(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<DieRollFilter> {
    let any = DieRollFilter {
        minimum: None,
        maximum: None,
        batch: false,
    };
    cursor.enter("event.player.roll.dice");
    if word_at(cursor, 0, "one") {
        cursor.consume_phrase(&["one", "or", "more", "dice"])?;
        return Ok(DieRollFilter { batch: true, ..any });
    }
    cursor.consume("a")?;
    if word_at(cursor, 0, "die") {
        cursor.consume("die")?;
        return Ok(any);
    }
    cursor.enter("event.player.roll.result");
    let value = cursor
        .peek()
        .and_then(|raw| raw.parse::<i64>().ok())
        .filter(|value| *value >= 1)
        .ok_or_else(|| cursor.fail("`die`, `one or more dice` or a positive die result"))?;
    consume_verb_word(cursor)?;
    let (minimum, maximum) = if word_at(cursor, 0, "or") {
        cursor.enter("event.player.roll.comparator");
        if word_at(cursor, 1, "higher") {
            cursor.consume_phrase(&["or", "higher"])?;
            (Some(value), None)
        } else if word_at(cursor, 1, "lower") {
            cursor.consume_phrase(&["or", "lower"])?;
            (None, Some(value))
        } else {
            return Err(cursor.fail("a die-result comparator (`or higher` or `or lower`)"));
        }
    } else {
        (Some(value), Some(value))
    };
    if word_at(cursor, 0, "on") {
        cursor.enter("event.player.roll.die");
        cursor.consume_phrase(&["on", "a", "die"])?;
    }
    Ok(DieRollFilter {
        minimum,
        maximum,
        batch: false,
    })
}

/// `that isn't a mana ability` at `offset` (CR 605.1a), a lexical probe.
fn non_mana_relative_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "that")
        && cursor.peek_ahead(offset + 1).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("isn't") || raw.eq_ignore_ascii_case("isn’t")
        })
        && word_at(cursor, offset + 2, "a")
        && word_at(cursor, offset + 3, "mana")
        && word_at(cursor, offset + 4, "ability")
}

/// `, if it isn't a mana ability,` at the cursor (CR 603.4, 605.1a): the
/// intervening condition on the activated ability the event observes,
/// closed by the comma the enclosing envelope owns. A lexical probe.
fn intervening_non_mana_at(cursor: &OracleTokenCursor<'_>) -> bool {
    intervening_non_mana_at_offset(cursor, 0)
}

/// `intervening_non_mana_at` at a lookahead offset. A lexical probe.
fn intervening_non_mana_at_offset(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset) == Some(",")
        && word_at(cursor, offset + 1, "if")
        && word_at(cursor, offset + 2, "it")
        && cursor.peek_ahead(offset + 3).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("isn't") || raw.eq_ignore_ascii_case("isn’t")
        })
        && word_at(cursor, offset + 4, "a")
        && word_at(cursor, offset + 5, "mana")
        && word_at(cursor, offset + 6, "ability")
        && cursor.peek_ahead(offset + 7) == Some(",")
}

/// The activated ability an activation event names (CR 602.2):
///
/// ```text
/// AbilityQuery := ("a" | "an") ["loyalty"] "ability" ["of" SOURCE]
///                 ["that isn't a mana ability" | ", if it isn't a mana ability"]
/// SOURCE       := ("a" | "an") ObjectQuery   -- the object whose ability it is
/// ```
///
/// The kind is a property of the activation record: a loyalty ability, an
/// ability that isn't a mana ability (CR 605.1a), or any activated ability,
/// mana abilities included. The source object is the shared object query,
/// read up to the non-mana restriction that qualifies the ability, not the
/// object. The intervening `if it isn't a mana ability` reads a static
/// property of the activated ability, true at both of its checks exactly
/// when the relative clause is (CR 603.4); it is the same restriction.
fn recognize_activated_ability_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ActivatedAbilityKind, Option<PlayerEventCardObject>)> {
    cursor.enter("event.player.ability-query.article");
    let article = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .filter(|raw| raw == "a" || raw == "an")
        .ok_or_else(|| cursor.fail("`a` or `an` before the activated ability"))?;
    cursor.consume(&article)?;
    cursor.enter("event.player.ability-query.noun");
    let loyalty = word_at(cursor, 0, "loyalty");
    if loyalty {
        cursor.consume("loyalty")?;
    }
    // `an exhaust ability`: the keyword labelling an activated ability, by
    // its catalog identity (`power-up`).
    // The mechanic catalog names it as `ActivationKeyword` does for `each
    // exhaust ability` (one shared label reader).
    let labelled = (!loyalty)
        .then(|| {
            crate::oracle::ability_catalog::match_catalog_mechanic(
                cursor.token_slice(cursor.position(), usize::MAX),
                0,
            )
        })
        .flatten()
        .filter(|matched| word_at(cursor, matched.end_token, "ability"))
        .and_then(|matched| {
            super::ActivationKeyword::from_canonical_id(matched.canonical_id)
                .map(|keyword| (keyword, matched.end_token))
        });
    if let Some((_, width)) = labelled {
        cursor.advance_to(cursor.position() + width)?;
    }
    let labelled = labelled.map(|(keyword, _)| keyword);
    cursor.consume("ability")?;
    let source = if word_at(cursor, 0, "of") {
        cursor.enter("event.player.ability-query.source");
        cursor.consume("of")?;
        let article = cursor
            .peek()
            .map(str::to_ascii_lowercase)
            .filter(|raw| raw == "a" || raw == "an")
            .ok_or_else(|| cursor.fail("`a` or `an` before the ability's source object"))?;
        cursor.consume(&article)?;
        // The relative clause or the intervening `, if it isn't a mana
        // ability,` qualifies the ability: the object query ends before
        // it, so a comma-separated source list (`an artifact, creature, or
        // land that isn't a mana ability`) stays one query. Without either
        // it ends at the event's punctuation.
        let sentence = (0..)
            .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
            .take_while(|(_, raw)| !matches!(*raw, "." | ";"))
            .map(|(offset, _)| offset)
            .collect::<Vec<_>>();
        let end = sentence
            .iter()
            .copied()
            .find(|offset| {
                non_mana_relative_at(cursor, *offset)
                    || intervening_non_mana_at_offset(cursor, *offset)
            })
            .or_else(|| {
                sentence
                    .iter()
                    .copied()
                    .find(|offset| cursor.peek_ahead(*offset) == Some(","))
            })
            .unwrap_or(sentence.len());
        // `on the battlefield` closes the source query: the zone the object
        // is in, an attribute of the activation (CR 602.2), not a predicate.
        let on_battlefield = end >= 3
            && word_at(cursor, end - 3, "on")
            && word_at(cursor, end - 2, "the")
            && word_at(cursor, end - 1, "battlefield");
        let query_end = cursor.position() + if on_battlefield { end - 3 } else { end };
        cursor.enter("event.player.ability-query.source-query");
        let query = cursor.bounded(query_end, recognize_object_query)?;
        let zone = if on_battlefield {
            cursor.enter("event.player.ability-query.source-zone");
            cursor.consume_phrase(&["on", "the", "battlefield"])?;
            Some(super::CardZoneName::Battlefield)
        } else {
            None
        };
        cursor.enter("event.player.ability-query.source-domain");
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Card) && query.predicate.has_nominal_head(),
            "an ability source object with a nominal head",
        )?;
        let exclude_source = query.exclude_source;
        Some(PlayerEventCardObject {
            zone,
            query,
            exclude_source,
            selection: PlayerEventCardSelection::One,
            cause: None,
        })
    } else {
        None
    };
    cursor.enter("event.player.ability-query.relative");
    if loyalty {
        // A loyalty ability is never a mana ability (CR 606.3).
        return Ok((ActivatedAbilityKind::Loyalty, source));
    }
    if let Some(keyword) = labelled {
        // The labelling keywords add activation rules to abilities that
        // are not mana abilities (CR 702.142a, 702.177a, 702.193a); the
        // written restriction repeats that.
        if non_mana_relative_at(cursor, 0) {
            cursor.advance_to(cursor.position() + 5)?;
        }
        return Ok((ActivatedAbilityKind::Labelled(keyword), source));
    }
    if non_mana_relative_at(cursor, 0) {
        cursor.advance_to(cursor.position() + 5)?;
        return Ok((ActivatedAbilityKind::NonMana, source));
    }
    if intervening_non_mana_at(cursor) {
        // The comma closing the condition stays for the envelope.
        cursor.enter("event.player.ability-query.intervening-non-mana");
        cursor.advance_to(cursor.position() + 7)?;
        return Ok((ActivatedAbilityKind::NonMana, source));
    }
    Ok((ActivatedAbilityKind::Any, source))
}

/// Reads `ACTOR attack(s) with ATTACKERS` (CR 508.1): one attack
/// declaration of the actor containing the attackers of the shared
/// quantified subject:
///
/// ```text
/// ATTACKERS := N "or" "more" ["other"] Collection  -- at least N, `other`
///                                                     excludes the source
///            | "your" "commander"                   -- at least one of them
/// ```
///
/// The attacking player controls the attackers, so the query carries no
/// second controller relation. The event clause owns the comma after the
/// attackers: the collection is read up to it, never across it into the
/// body (`with three or more creatures, creatures you control get ...`).
pub(in crate::oracle::canonical) fn recognize_player_attack_declaration(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<AttackDeclarationNode> {
    cursor.enter("event.attack-declaration.actor");
    let attacker = try_recognize_event_actor_scope(cursor)?
        .ok_or_else(|| cursor.fail("an attacking player"))?;
    let agreement = if attacker == EventActorScope::Controller {
        VerbAgreement::Base
    } else {
        VerbAgreement::ThirdPersonSingular
    };
    cursor.enter("event.attack-declaration.verb");
    consume_lemma(cursor, VerbLemma::Attack, agreement)?;
    cursor.enter("event.attack-declaration.with");
    cursor.consume("with")?;
    let source_alternative = super::source_reference_starts_at(
        cursor.position(),
        cursor.peek(),
        name_links,
        name_failure,
    );
    if source_alternative {
        cursor.enter("event.attack-declaration.source-alternative");
        let source = super::recognize_source_reference(cursor, name_links, name_failure)?;
        cursor.require(
            source == LocalObjectReference::SourceSelf,
            "the current source among the attackers",
        )?;
        cursor.consume("and/or")?;
    }
    let commander = super::your_commander_starts(cursor);
    let boundary = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .find(|(_, raw)| *raw == ",")
        .map(|(offset, _)| cursor.position() + offset);
    let mut attackers = match boundary {
        Some(boundary) => cursor.limited(boundary, recognize_quantified_event_subject)?,
        None => recognize_quantified_event_subject(cursor)?,
    };
    cursor.enter("event.attack-declaration.attackers");
    // `attack with your commander` (CR 903.3, 508.1): a declaration that
    // contains at least one of the controller's commanders, one event per
    // declaration however many of them attack.
    if commander {
        attackers.multiplicity = EventMultiplicity::PerEvent { minimum: 1 };
    }
    cursor.require(
        matches!(attackers.multiplicity, EventMultiplicity::PerEvent { .. }),
        "`N or more` attackers of one declaration",
    )?;
    cursor.require(
        attackers.query.controller.is_none(),
        "attackers without a second controller relation",
    )?;
    Ok(AttackDeclarationNode {
        attacker,
        attackers,
        source: None,
        source_alternative,
    })
}

/// The attackers' controller relation a player actor writes: the attacking
/// player controls every attacker it declares (CR 508.1a).
fn attacker_controller_of(actor: EventActorScope) -> Option<super::ObjectControllerScope> {
    match actor {
        EventActorScope::Controller => Some(super::ObjectControllerScope::AbilityController),
        EventActorScope::Opponent => {
            Some(super::ObjectControllerScope::OpponentOfAbilityController)
        }
        EventActorScope::AnyPlayer => None,
    }
}

/// Reads `ACTOR attack(s) RECIPIENT [or RECIPIENT]... [with N or more
/// ATTACKERS]` (CR 508.1, 603.2c): one attack declaration of the actor, once
/// per attacked recipient. A player attacking is the declaration of the
/// attackers that player controls, so the occurrence is the shared
/// quantified attack event (`one or more creatures you control attack a
/// player`) with the actor as the attackers' controller relation. The
/// recipient reader and the attackers' query are the shared ones; `with`
/// refines the attackers (default: at least one creature).
///
/// `Err` before the recipient is a candidate mismatch (`Whenever you
/// attack,` is the fixed player event); the enclosing clause owns the
/// boundary.
pub(in crate::oracle::canonical) fn recognize_player_attack_recipient_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::ObjectEventNode> {
    cursor.enter("event.player-attack.actor");
    let actor = try_recognize_event_actor_scope(cursor)?
        .ok_or_else(|| cursor.fail("an attacking player"))?;
    let agreement = if actor == EventActorScope::Controller {
        VerbAgreement::Base
    } else {
        VerbAgreement::ThirdPersonSingular
    };
    // A sink state: the failure's owner names the lemma the lexicon reads
    // at the verb (`failure_owner.rs`), not this frame's expected `attack`.
    cursor.enter("event.player-attack.verb");
    consume_lemma(cursor, VerbLemma::Attack, agreement)?;
    cursor.enter("event.player-attack.recipient");
    cursor.require(
        attacked_recipient_starts(cursor),
        "an attacked player, planeswalker or battle after `attack(s)`",
    )?;
    let attacked = recognize_attacked_recipients(cursor)?;
    let controller = attacker_controller_of(actor);
    let subject = if word_at(cursor, 0, "with") {
        cursor.enter("event.player-attack.attackers");
        cursor.consume("with")?;
        let attackers = recognize_quantified_event_subject(cursor)?;
        cursor.require(
            matches!(attackers.multiplicity, EventMultiplicity::PerEvent { .. }),
            "`N or more` attackers of one declaration",
        )?;
        cursor.require(
            attackers.query.controller.is_none() && !attackers.exclude_source,
            "attackers without a second controller relation or source exclusion",
        )?;
        QuantifiedEventSubjectNode {
            query: ObjectQueryNode {
                controller,
                ..attackers.query
            },
            ..attackers
        }
    } else {
        QuantifiedEventSubjectNode {
            multiplicity: EventMultiplicity::PerEvent { minimum: 1 },
            query: ObjectQueryNode {
                predicate: super::ObjectPredicate::CardType(super::ObjectCardType::Creature),
                controller,
                exclude_source: false,
            },
            exclude_source: false,
        }
    };
    cursor.enter("event.player-attack.complete");
    Ok(super::ObjectEventNode {
        subject,
        verb: super::ObjectEventVerb::Attack,
        damage: None,
        alone: false,
        attacked,
        modifiers: super::EventModifierTail::default(),
    })
}

/// Whether an attacked recipient starts `offset` tokens after the cursor: a
/// player actor (`you`, `a player`, `an opponent`), the partitive `one of
/// your opponents`, a determiner of a permanent query (`a planeswalker`) or
/// a definite player relation (`the player with the most life`), which the
/// recipient reader owns and rejects at its predicate when unsupported.
fn attacked_recipient_starts_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let word = |extra: usize, expected: &str| {
        cursor
            .peek_ahead(offset + extra)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    ["you", "a", "an"].iter().any(|start| word(0, start))
        || (word(0, "one") && word(1, "of"))
        || (word(0, "the") && word(1, "player"))
}

/// Whether an attacked recipient starts at the cursor after `attack(s)`.
pub(in crate::oracle::canonical) fn attacked_recipient_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    attacked_recipient_starts_at(cursor, 0)
}

/// `one of your opponents` (CR 102.3): the partitive names one member of the
/// ability controller's opponents, the same player relation as `an opponent`.
fn consume_partitive_opponent(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<bool> {
    let partitive = ["one", "of", "your", "opponents"];
    if !partitive.iter().enumerate().all(|(offset, word)| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    }) {
        return Ok(false);
    }
    cursor.enter("event.attacked-recipient.partitive-opponent");
    cursor.consume_phrase(&partitive)?;
    Ok(true)
}

/// `a player who VERB ...` / `an opponent who VERB ...` after the attacked
/// player (CR 506.2): the shared player relative predicate of player
/// populations, about the one attacked player. A superlative compares the
/// player with the whole population and an exclusion names a second player;
/// neither is a predicate of the attacked player alone. A relative clause
/// the shared grammar does not type fails at its own state, never dropped.
fn recognize_attacked_player_relative(
    cursor: &mut OracleTokenCursor<'_>,
    actor: EventActorScope,
) -> MachineResult<AttackedRecipientNode> {
    cursor.enter("event.attacked-recipient.player-relative");
    let players = match actor {
        EventActorScope::AnyPlayer => super::PlayerSetReferenceNode::EachPlayer,
        EventActorScope::Opponent => super::PlayerSetReferenceNode::OpponentsOfAbilityController,
        EventActorScope::Controller => {
            return Err(cursor.fail("a third-person attacked player before `who`"));
        }
    };
    let query = super::recognize_player_population_restriction(
        cursor,
        players,
        false,
        &super::PlayerRelativeContext::default(),
    )?;
    cursor.enter("event.attacked-recipient.player-relative.member-predicate");
    cursor.require(
        query.except.is_none()
            && matches!(
                query.predicate,
                Some(
                    super::PlayerRelativePredicate::State { .. }
                        | super::PlayerRelativePredicate::History(_)
                )
            ),
        "a predicate of the attacked player alone (no superlative or exclusion)",
    )?;
    Ok(AttackedRecipientNode::PlayerWhere { actor, query })
}

/// `the player with the most life [or tied for most life]` after `attack(s)`
/// (CR 506.2): the shared player superlative (`player_set.rs`) over every
/// player, about the attacked player. Without `or tied` the definite
/// description names only a sole holder (`unique`); the restatement `or
/// tied for [the] EXTREMUM MEASURE` admits every tied player and must
/// repeat the superlative's own extremum and measure. Any other relative
/// predicate is not a superlative and fails at its own state.
fn recognize_attacked_superlative_player(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AttackedRecipientNode> {
    cursor.enter("event.attacked-recipient.player-predicate");
    cursor.consume_phrase(&["the", "player"])?;
    let mut query = super::recognize_player_population_restriction(
        cursor,
        super::PlayerSetReferenceNode::EachPlayer,
        false,
        &super::PlayerRelativeContext::default(),
    )?;
    cursor.enter("event.attacked-recipient.player-superlative");
    let Some(super::PlayerRelativePredicate::Superlative { measure, extremum }) = &query.predicate
    else {
        return Err(cursor.fail("a superlative attacked player (`the player with the most life`)"));
    };
    cursor.require(
        query.except.is_none() && !query.excluding_controller,
        "a superlative over every player of the game",
    )?;
    let tied = super::recognize_superlative_tie(cursor, None)?;
    if tied {
        cursor.enter("event.attacked-recipient.player-superlative.tied");
        let restated = cursor
            .peek()
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let same_extremum = match extremum {
            super::PlayerExtremum::Greatest => {
                matches!(restated.as_str(), "most" | "highest" | "greatest")
            }
            super::PlayerExtremum::Least => {
                matches!(restated.as_str(), "least" | "fewest" | "lowest")
            }
        };
        cursor.require(
            same_extremum && *measure == super::PlayerStateMeasure::Life,
            "`or tied for` restating the same life superlative",
        )?;
        consume_verb_word(cursor)?;
        cursor.consume("life")?;
        if matches!(restated.as_str(), "highest" | "lowest" | "greatest") {
            cursor.consume("total")?;
        }
    }
    query.unique = !tied;
    Ok(AttackedRecipientNode::PlayerWhere {
        actor: EventActorScope::AnyPlayer,
        query,
    })
}

/// Reads `RECIPIENT [or RECIPIENT]...` after `attack(s)` (CR 506.2, 508.1b):
/// a player relative to the ability controller (`you`, `an opponent`, `one
/// of your opponents`, `a player`) or a planeswalker or battle (`a
/// planeswalker you control`) read by the shared object query. The
/// alternatives are one attribute of the attack pattern, not separate
/// events. `or` continues the list only when another recipient follows; an
/// `or` before another verb (`attacks a planeswalker or blocks`) belongs to
/// the enclosing occurrence union.
pub(in crate::oracle::canonical) fn recognize_attacked_recipients(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<AttackedRecipientNode>> {
    let mut recipients = Vec::new();
    loop {
        cursor.enter("event.attacked-recipient");
        if consume_partitive_opponent(cursor)? {
            recipients.push(AttackedRecipientNode::Player(EventActorScope::Opponent));
        } else if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        {
            // `the player with the most life [or tied for most life]`: the
            // shared superlative over every player, about the attacked one.
            recipients.push(recognize_attacked_superlative_player(cursor)?);
        } else if let Some(actor) = try_recognize_event_actor_scope(cursor)? {
            // `with` after the recipient is the attackers' clause (`attacks
            // you with two or more creatures`); `who` restricts the player.
            if word_at(cursor, 0, "who") {
                recipients.push(recognize_attacked_player_relative(cursor, actor)?);
            } else {
                recipients.push(AttackedRecipientNode::Player(actor));
            }
        } else {
            let article = cursor
                .peek()
                .map(str::to_ascii_lowercase)
                .filter(|raw| raw == "a" || raw == "an")
                .ok_or_else(|| cursor.fail("a player or `a`/`an` attacked permanent"))?;
            cursor.consume(&article)?;
            cursor.enter("event.attacked-recipient.query");
            let query = recognize_object_query(cursor)?;
            cursor.enter("event.attacked-recipient.domain");
            cursor.require(
                query.predicate.supports_domain(ObjectKind::Permanent)
                    && query.predicate.has_nominal_head()
                    && !query.exclude_source,
                "an attacked permanent with a nominal head",
            )?;
            recipients.push(AttackedRecipientNode::Permanent(query));
        }
        if !(cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
            && attacked_recipient_starts_at(cursor, 1))
        {
            return Ok(recipients);
        }
        cursor.enter("event.attacked-recipient.union");
        cursor.consume("or")?;
    }
}

/// The player forms of the command-zone events (CR 701.31, 701.32, 312.5,
/// 901.9):
///
/// ```text
/// CommandEvent := "you" "planeswalk" ("to" CommandCard | "away" "from" CommandCard
///                                    | "here" | "away" "from" "here")
///               | "you" "encounter" CommandCard
///               | "you" "set" Scheme "in" "motion"
///               | "you" "roll" "the" "planar" "die"
/// CommandCard  := SOURCE-NAME | "this" ("plane" | "phenomenon") | "this" BOUNDARY
/// Scheme       := "this" "scheme" | ("a" | "an") ["ongoing" | "non-ongoing"] "scheme"
/// ```
///
/// `here` names the plane printing the ability (`planeswalk here` is the
/// planeswalk to it). Only `you` acts: the planar controller alone
/// planeswalks and rolls the planar die, the archenemy alone sets schemes in
/// motion (CR 701.31a, 701.32a, 901.9), and that player controls the
/// face-up card whose ability reads the event (CR 311.5, 314.5). Another
/// actor fails on the actor; the face class that may observe each event is
/// checked by the triggered-ability parent.
pub(in crate::oracle::canonical) fn recognize_command_zone_player_event(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<super::CommandZoneEventNode> {
    use super::CommandZoneEventNode as Event;
    // A lexical claim: another player event (`you roll a die`, `you attack`)
    // fails here at its actor, before any reader that reads further, so
    // its own diagnostic is kept.
    cursor.enter("event.command-zone.actor");
    let verb = cursor
        .peek_ahead(1)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let claimed = word_at(cursor, 0, "you")
        && match verb.as_str() {
            "planeswalk" | "encounter" | "set" => true,
            "roll" => word_at(cursor, 2, "the") && word_at(cursor, 3, "planar"),
            _ => false,
        };
    if !claimed {
        return Err(
            cursor.fail("`chaos ensues` or `you planeswalk|encounter|set|roll the planar die`")
        );
    }
    cursor.consume("you")?;
    cursor.enter("event.command-zone.verb");
    match verb.as_str() {
        "planeswalk" => {
            cursor.consume("planeswalk")?;
            cursor.enter("event.command-zone.planeswalk.direction");
            let away = if word_at(cursor, 0, "away") {
                cursor.consume_phrase(&["away", "from"])?;
                true
            } else if word_at(cursor, 0, "to") {
                cursor.consume("to")?;
                false
            } else if word_at(cursor, 0, "here") {
                false
            } else {
                return Err(cursor.fail("`to`, `away from` or `here` after `planeswalk`"));
            };
            cursor.enter("event.command-zone.planeswalk.plane");
            if word_at(cursor, 0, "here") {
                cursor.consume("here")?;
            } else {
                recognize_command_card_reference(cursor, name_links, name_failure, "plane")?;
            }
            Ok(if away {
                Event::PlaneswalkedAwayFrom
            } else {
                Event::PlaneswalkedTo
            })
        }
        "encounter" => {
            cursor.consume("encounter")?;
            cursor.enter("event.command-zone.encounter.phenomenon");
            recognize_command_card_reference(cursor, name_links, name_failure, "phenomenon")?;
            Ok(Event::Encountered)
        }
        "set" => {
            cursor.consume("set")?;
            cursor.enter("event.command-zone.scheme");
            let event = if word_at(cursor, 0, "this") {
                cursor.consume_phrase(&["this", "scheme"])?;
                Event::SourceSchemeSetInMotion
            } else {
                let article = cursor
                    .peek()
                    .map(str::to_ascii_lowercase)
                    .filter(|raw| raw == "a" || raw == "an")
                    .ok_or_else(|| cursor.fail("`this scheme` or `a scheme`"))?;
                cursor.consume(&article)?;
                cursor.enter("event.command-zone.scheme.supertype");
                let ongoing = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                    Some("ongoing") => Some(true),
                    Some("non-ongoing") => Some(false),
                    _ => None,
                };
                if ongoing.is_some() {
                    let raw = cursor.peek().unwrap_or_default().to_string();
                    cursor.consume(&raw)?;
                }
                cursor.enter("event.command-zone.scheme.noun");
                cursor.consume("scheme")?;
                Event::SchemeSetInMotion { ongoing }
            };
            cursor.enter("event.command-zone.scheme.motion");
            cursor.consume_phrase(&["in", "motion"])?;
            Ok(event)
        }
        "roll" => {
            cursor.enter("event.command-zone.planar-die");
            cursor.consume_phrase(&["roll", "the", "planar", "die"])?;
            Ok(Event::PlanarDieRolled)
        }
        _ => Err(cursor.fail("`planeswalk`, `encounter`, `set` or `roll`")),
    }
}

/// The command-zone card an event names: the source's printed name, `this
/// NOUN` with the face class noun, or a bare `this` closed by the clause
/// boundary (`When you encounter this,`). Any other object fails.
fn recognize_command_card_reference(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
    noun: &str,
) -> MachineResult<()> {
    if super::current_source_name_at(cursor) {
        super::recognize_source_reference(cursor, name_links, name_failure)?;
        return Ok(());
    }
    cursor.enter("event.command-zone.card.this");
    cursor.consume("this")?;
    if word_at(cursor, 0, noun) {
        cursor.consume(noun)?;
        return Ok(());
    }
    cursor.enter("event.command-zone.card.boundary");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw == "," || raw.eq_ignore_ascii_case("and")),
        "the face-class noun after `this`, or the clause boundary",
    )
}

#[cfg(test)]
#[path = "player_event_tests.rs"]
mod tests;
