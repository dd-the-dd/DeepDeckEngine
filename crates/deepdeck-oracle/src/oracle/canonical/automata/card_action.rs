//! Atomic actions over a previously observed card collection. No sentence recipes.
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::selection_method::{
    CollectionSelectionMethod, recognize_postfix_selection_method,
};
use super::*;
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardOperandNode {
    Reference(CardCollectionReferenceNode),
    Selection(CardSelectionOperandNode),
    ZoneCollection(CardZoneCollectionNode),
    Targets(CardTargetOperandNode),
    /// `up to one target creature card and up to one target land card from
    /// your graveyard`: several declared card target slots sharing one
    /// written origin (CR 115.1, 601.2c). Each slot is its own declaration
    /// with its own count; the action affects every declared card together.
    TargetList(Vec<CardTargetOperandNode>),
    LibraryTop(CardLibraryTopNode),
    /// `the top|bottom [N] [QUERY] card(s) of OWNER graveyard`: positioned
    /// cards of one ordered graveyard, fixed when the action begins.
    GraveyardPosition(CardGraveyardPositionNode),
    /// `the copy` / `the copies` / `any number of the copies`: the card
    /// copies the preceding copy action of this program created (CR
    /// 707.12). `plural` admits every copy, each cast or not (CR 707.12a).
    CardCopies {
        plural: bool,
    },
    /// A choice among cards of a hidden zone or from outside the game.
    HiddenChoice(HiddenCardChoiceNode),
    /// `target face-down creature`: declared face-down permanents, whose
    /// hidden front face only a look reads (CR 708.5). No other verb takes
    /// a permanent as a card operand.
    PermanentTargets(TargetListNode),
    /// `your commander from the command zone` (CR 408.1, 903.3): the
    /// controller's cards in their own command zone matching the predicate.
    /// The command zone holds only the cards its holder owns there, so the
    /// predicate keeps the commander designation and its ownership.
    CommandZone {
        predicate: ObjectPredicate,
    },
    /// A card-collection pronoun (`it`, `that card`, `them`, `those cards`)
    /// read where the binding environment names a typed object antecedent:
    /// the ability's source, a declared target, the event's object, the
    /// object an earlier action moved, or a set it produced. The lowerer
    /// reads the program's observed card collection when it has one (the
    /// collection is the nearer antecedent of a card pronoun) and the typed
    /// object otherwise, as the card that object is or became (CR 400.7).
    ObjectAntecedent {
        reference: CardCollectionReferenceNode,
        object: PermanentEffectReference,
    },
    /// `those QUERY cards`: the plural card-collection antecedent restated
    /// with a card query. The lowerer requires the query to be exactly the
    /// filter that produced the antecedent (`reveal cards until you reveal
    /// two land cards. Put those land cards onto the battlefield`).
    RestatedAntecedent {
        predicate: ObjectPredicate,
    },
}

/// The frame facts a card action reads from its enclosing program: whether
/// the ability source can answer numeric reads (a resolution-owned query may
/// then compare with its counters or characteristics, CR 608.2h), and the
/// name links a source-control window resolves a printed name with.
#[derive(Clone, Copy)]
pub(in crate::oracle::canonical) struct CardActionReadContext<'a> {
    pub source_available: bool,
    pub preposed_duration: Option<&'a EffectDurationNode>,
    pub name_links: &'a [crate::oracle::syntax::ResolvedNameLink],
    pub name_failure: Option<&'a crate::oracle::syntax::NameResolutionFailure>,
}

impl<'a> CardActionReadContext<'a> {
    /// The facts of one effect program position.
    pub(in crate::oracle::canonical) fn of(
        context: &'a EffectRecognitionContext,
        name_links: &'a [crate::oracle::syntax::ResolvedNameLink],
        name_failure: Option<&'a crate::oracle::syntax::NameResolutionFailure>,
    ) -> Self {
        Self {
            source_available: context.source.is_some()
                || context.activation_source_availability
                    == ExplicitActivationSourceAvailability::RetainedBattlefieldPermanent,
            preposed_duration: context.preposed_duration.as_ref(),
            name_links,
            name_failure,
        }
    }

    fn without_preposed_duration(self) -> Self {
        Self {
            preposed_duration: None,
            ..self
        }
    }
}

/// Where the cards of a hidden choice are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HiddenCardSourceNode {
    /// `from outside the game` (CR 400.11a: the sideboard). Only cards the
    /// choosing player owns are there.
    OutsideGame,
    /// `from your|target player's hand|graveyard|library`, `in your
    /// graveyard`.
    Zone {
        zone: CardZoneName,
        owner: CardZoneOwnerNode,
    },
    /// `exiled with SOURCE`, `that was exiled with SOURCE`: the cards the
    /// ability source exiled with its linked abilities (CR 607.2a), all in
    /// exile. Only a random pick reads it here; a chosen card of the linked
    /// exile is the card selection operand's.
    LinkedExile,
    /// New cards created outside the game for the choosing player (the
    /// digital card actions, `digital_card_action.rs`): conjured, drafted
    /// or duplicated cards the move then brings into the game.
    Created(CreatedCardSourceNode),
}

/// `QUANTITY PREDICATE card(s) you own from outside the game` or
/// `QUANTITY PREDICATE card(s) at random from ZONE`: a quantity, a card
/// predicate, a source and a selection policy as independent slots. The
/// chosen cards are the observed collection of a later `it`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct HiddenCardChoiceNode {
    pub quantity: CardSelectionQuantityNode,
    pub predicate: ObjectPredicate,
    pub source: HiddenCardSourceNode,
    /// `at random`: the engine selects with its replayable random source.
    pub random: bool,
}

/// The base-cost policy of a cast during resolution or of a casting
/// permission (CR 118.9, 601.2f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardCastCostNode {
    /// The spell's mana cost and every other cost.
    Printed,
    /// `without paying its|their mana cost(s)` (CR 118.9a).
    WithoutManaCost,
    /// `by paying COST rather than paying its mana cost` (CR 118.9).
    Alternative(ManaCostNode),
    /// `by paying life equal to its mana value | by paying an amount of
    /// {E} equal to its mana value | by discarding a card rather than paying
    /// its mana cost` (CR 118.9): an alternative cost that is not mana.
    AlternativeNonMana(NonManaCastCostNode),
}

/// A non-mana alternative base cost of a cast frame (CR 118.9). The amount
/// equal to the spell's mana value is the mana value of what is actually
/// cast (CR 202.3), evaluated when the cost is determined (CR 601.2f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum NonManaCastCostNode {
    /// `paying life equal to its|the spell's|that spell's mana value`.
    LifeEqualToManaValue,
    /// `paying an amount of {E} equal to its mana value` (CR 107.14, 122.1).
    PlayerCountersEqualToManaValue(crate::oracle::counter_name::CounterName),
    /// `discarding N card(s)` (CR 701.9).
    Discard(NumericExpression),
}

/// Whose graveyard a cast spell's exile replacement watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastGraveyardOwnerNode {
    /// `your graveyard`: only a spell the controller owns (CR 404.1).
    Controller,
    /// `a graveyard`, `their graveyard`, `its owner's graveyard`.
    Any,
}

/// `If that spell|those spells|a [PREDICATE] spell cast this way would be
/// put into GRAVEYARD, exile it|them instead.` (CR 614.1a): a replacement of
/// the graveyard destination of each spell the action casts, from wherever
/// the spell would go there (resolution or a counter).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastGraveyardExileNode {
    /// The spells cast this way the replacement applies to; `None` is all.
    pub predicate: Option<ObjectPredicate>,
    pub graveyard: CastGraveyardOwnerNode,
}

/// The player a permission is granted to (CR 608.2c): the controller of
/// the ability (`you may play it`) or the owner of the permitted card, a
/// player derived from the card itself (`its owner may play it`, CR 108.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardPermissionGranteeNode {
    Controller,
    /// `its owner`: the owner of the one permitted card, read when the
    /// permission is granted (the card is in exile, so its owner is fixed).
    CardOwner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardPermissionVerb {
    Play,
    Cast,
    /// `you may look at CARDS for as long as they remain exiled` (CR 406.3,
    /// 401.2): the grantee may look at hidden cards while the window lasts;
    /// nothing is played or cast.
    Look,
}

/// A permission window that the shared effect duration does not name: it
/// ends on a zone change of the permitted cards or on a later event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardPermissionWindowNode {
    /// `for as long as it|that card|they|those cards remain(s) exiled`: each
    /// permission ends when its card leaves exile (CR 400.7, 611.2b).
    WhileInExile,
    /// `until your next end step`: through the beginning of the controller's
    /// next end step.
    UntilYourNextEndStep,
    /// `until you exile another card with this NOUN`: the next card the source
    /// exiles replaces the permission (CR 607.2a linked exile).
    UntilSourceExilesAnother,
    /// `until [the beginning of] your next upkeep`: it ends as the
    /// controller's next upkeep begins (CR 503.1). No player receives
    /// priority in the untap step before it (CR 502.4), so the window and
    /// `until your next turn` admit the same plays.
    UntilYourNextUpkeep,
    /// A preposed `during your next turn`: the permission applies only
    /// during the controller's next turn (CR 500.1), not before it.
    DuringYourNextTurn,
}

/// One cast/play frame (CR 601.2, 608.2g) with independent slots:
/// optionality (`you may cast` or an imperative `cast` performed if able),
/// the cards (a bound card, declared card targets, a card query with its
/// origin, or the copies a copy action created), the base-cost policy, the
/// window and the graveyard exile replacement of the spells cast. With a
/// window it is a player permission; without one the cards are cast while
/// the effect resolves. A trailing `if CONDITION` stays with the sequence's
/// postposed condition. The static self-cast permission of a card is a
/// different frame (`ability-frame.permission`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardPermissionNode {
    pub verb: CardPermissionVerb,
    /// Who may play or cast the cards; only a later permission (a window)
    /// is granted to a player other than the controller.
    pub grantee: CardPermissionGranteeNode,
    pub cards: CardOperandNode,
    /// `cast it from your graveyard`: the zone the text names for bound
    /// cards (CR 601.2a: a card is cast from the zone it is in). The cast
    /// reads only that zone; a bound card elsewhere is not cast.
    pub origin: Option<CardZoneName>,
    pub duration: Option<EffectDurationNode>,
    /// A window the shared duration does not name, trailing or preposed.
    /// Never present together with `duration`.
    pub window: Option<CardPermissionWindowNode>,
    /// `you may` (true) or an imperative `cast` (false), which the player
    /// performs if able (CR 608.2g).
    pub optional: bool,
    /// `you may look at and play CARDS`: the grantee may also look at the
    /// permitted cards while the permission lasts (a face-down exiled card
    /// is hidden otherwise, CR 406.3).
    pub look: bool,
    /// The base-cost policy. Without a window, a free cast happens while
    /// the ability resolves (CR 608.2g), not later.
    pub cost: CardCastCostNode,
    /// The spending allowance of the permitted casts (CR 609.4b): `, and
    /// mana of any type can be spent to cast that spell`, `and you may spend
    /// mana as though it were mana of any color to cast it`, or the same
    /// allowance in the following sentence (`Mana of any type can be spent
    /// to cast spells this way.`, `If you cast a spell this way, ...`).
    pub spending: Option<ManaSpendAllowanceNode>,
    /// The following `If that spell would be put into a graveyard, exile it
    /// instead.` sentence, which amends exactly the spells this frame casts.
    pub graveyard_exile: Option<CastGraveyardExileNode>,
    /// The following `A spell cast [by an opponent] this way costs {N} more
    /// to cast.` sentence: a cost increase whose subject is exactly the
    /// spells this frame casts (CR 601.2f), never another spell.
    pub cost_increase: Option<CastCostIncreaseNode>,
    /// `if that spell's mana value is 4 or less` after the cast: a limit on
    /// the spell the cast would put on the stack (CR 601.2, 709.3: a split
    /// card is judged by the half cast), never a condition read on
    /// resolution. Only a cast while the effect resolves carries it.
    pub spell_limit: Option<ObjectPredicate>,
}

/// `if that|the spell's mana value ...` right after a cast: the resulting-spell
/// limit of the cast. Pure lookahead.
fn resulting_spell_limit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "if")
        && (peek_word(cursor, 1, "that") || peek_word(cursor, 1, "the"))
        && cursor.peek_ahead(2).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("spell's") || raw.eq_ignore_ascii_case("spell\u{2019}s")
        })
        && numeric_property_starts_at(cursor, 3)
}

/// `if that|the spell's PROPERTY is COMPARISON`: the shared numeric property
/// and its comparison tail, over the spell the cast creates. The compared
/// amount is evaluated once, as the cast is offered (CR 608.2c, 608.2h).
fn recognize_resulting_spell_limit(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("card-action.permit.spell-limit");
    let possessive = cursor.peek_ahead(2).unwrap_or("spell's").to_owned();
    let determiner = cursor.peek_ahead(1).unwrap_or("that").to_owned();
    cursor.consume_phrase(&["if", &determiner])?;
    cursor.consume(&possessive)?;
    let property = recognize_selector_numeric_property(cursor)?;
    cursor.enter("card-action.permit.spell-limit.copula");
    cursor.consume("is")?;
    super::recognize_admitted_property_comparison_tail(
        cursor,
        property,
        super::ComparisonRhsAdmission::ResolvingObjectCondition,
    )
}

/// `if it's a|an [QUERY] spell [with lesser mana value]` right after a cast:
/// the resulting spell itself, not the card, has to match (CR 601.3e, 709.3).
/// A cast performed while the effect resolves keeps the plain form as the
/// condition of its sentence, so only a cast with a stated window and a
/// comparison with an antecedent are claimed here. Pure lookahead.
fn resulting_spell_class_starts(cursor: &OracleTokenCursor<'_>, windowed: bool) -> bool {
    if !(peek_word(cursor, 0, "if")
        && (peek_word(cursor, 1, "it's") || peek_word(cursor, 1, "it\u{2019}s"))
        && (peek_word(cursor, 2, "a") || peek_word(cursor, 2, "an")))
    {
        return false;
    }
    let Some(noun) = (3..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";"))
        })
        .find(|offset| peek_word(cursor, *offset, "spell"))
    else {
        return false;
    };
    let mut after = cursor.clone();
    if after.advance_to(cursor.position() + noun + 1).is_err() {
        return false;
    }
    spell_comparison_starts(&after) || (windowed && matches!(after.peek(), None | Some(".")))
}

/// `if it's a|an [QUERY] spell [with ...]`: the shared spell query and its
/// mana-value comparison, over the spell the cast creates.
fn recognize_resulting_spell_class(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("card-action.permit.spell-class");
    cursor.consume("if")?;
    let copula = cursor.peek().unwrap_or("it's").to_owned();
    cursor.consume(&copula)?;
    let (phrase, comparison) =
        recognize_permitted_noun_phrase(cursor, frame, &[ObjectKind::Spell])?;
    cursor.enter("card-action.permit.spell-class.query");
    cursor.require(
        phrase.domain == Some(ObjectKind::Spell)
            && !phrase.exclude_source
            && phrase.query.relations().is_empty(),
        "an unscoped spell query",
    )?;
    let predicate = phrase.query.predicate().clone();
    Ok(match comparison {
        Some(comparison) => intersect_predicate(predicate, comparison),
        None => predicate,
    })
}

/// `if the two spells have the same mana value` (CR 202.3): the spell the
/// cast creates and the spell of the triggering cast. Pure lookahead.
fn two_spells_limit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["if", "the", "two", "spells", "have"]
        .iter()
        .enumerate()
        .all(|(offset, word)| peek_word(cursor, offset, word))
}

fn recognize_two_spells_limit(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("card-action.permit.two-spells");
    cursor.consume_phrase(&[
        "if", "the", "two", "spells", "have", "the", "same", "mana", "value",
    ])?;
    cursor.enter("card-action.permit.two-spells.antecedent");
    Ok(ObjectPredicate::NumericComparison {
        left: SelectorNumericProperty::ManaValue,
        operator: NumericComparisonOperator::Equal,
        right: Box::new(antecedent_spell_mana_value(cursor)?),
    })
}

/// `. A|Each spell cast [by an opponent] this way costs MANA more to cast`:
/// an increase of the total cost (CR 601.2f) of each spell this frame's
/// permission casts. `by an opponent` keeps the increase only for a caster
/// who is an opponent of the frame's controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastCostIncreaseNode {
    pub increase: ManaCostNode,
    pub opponents_only: bool,
}

impl CardPermissionNode {
    /// `without paying its|their mana cost(s)`.
    pub(in crate::oracle::canonical) fn without_paying_mana_cost(&self) -> bool {
        self.cost == CardCastCostNode::WithoutManaCost
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardActionNode {
    Look {
        count: NumericExpression,
        owner: LocalPlayerReference,
    },
    /// `look at OPERAND` over another player's hidden zone: the top cards of
    /// a declared player's library or a declared player's hand. Only the
    /// looking player sees the cards; they become the observed collection.
    LookAt(CardOperandNode),
    Reveal(CardOperandNode),
    /// `reveal|exile cards from the top of your library until you
    /// reveal|exile QUANTITY PREDICATE`: every revealed or exiled card is the
    /// observed collection; the last QUANTITY matching cards are the
    /// antecedent of `that card`. `verb` is the action performed on each
    /// card (CR 701.20a reveal, CR 406.3 exile).
    RevealUntil {
        quantity: NumericExpression,
        predicate: ObjectPredicate,
        owner: LocalPlayerReference,
        verb: CardCollectionVerb,
        stop: super::LibraryUntilStop,
    },
    Move {
        cards: CardOperandNode,
        destination: CardMoveDestinationNode,
    },
    Permit(CardPermissionNode),
    /// `copy CARD [twice|N times]` (CR 707.12): copies of a bound card in
    /// the zone it is in. The copies are the antecedent of `the copy` /
    /// `the copies`, which the following cast frame consumes.
    Copy {
        cards: CardOperandNode,
        count: NumericExpression,
    },
    /// `[you] choose SELECTION` (CR 608.2d): the controller chooses cards from
    /// an observed collection while the effect resolves. The choice is the
    /// singular or plural antecedent of a later `that card`, `it` or `them`.
    Choose(CardSelectionOperandNode),
    /// `[you] choose QUANTITY QUERY card(s) in|from ZONE` (CR 608.2d): the
    /// controller chooses cards of a named zone while the effect resolves.
    /// The chosen cards are the observed collection (the chosen-card binding)
    /// a later `that card`, `it` or `them` names, in that zone.
    ChooseFromZone(CardZoneCollectionNode),
    /// `choose target QUERY card(s) in ZONE` (CR 115.1, 601.2c): the
    /// instruction is the card target declaration itself; the declared
    /// cards are the collection a later `that card`, `it`, `them` or `the
    /// chosen card(s)` names, in that zone.
    ChooseTargetCards(CardTargetOperandNode),
    /// `[you] choose QUANTITY QUERY card(s) at random from|in ZONE`, `...
    /// at random [that was] exiled with SOURCE` (CR 608.2d): the game picks
    /// the cards with its replayable random source; `[you] choose ... from
    /// outside the game` (CR 400.11a): the controller picks among its own
    /// cards there. The picked cards are the observed collection a later
    /// `that card`, `it` or `them` names, in their zone.
    ChooseHidden(HiddenCardChoiceNode),
    /// `CARDS gain(s) flashback until end of turn` (CR 702.34a): a keyword
    /// the cards have where they are, fixed on resolution (CR 611.2c).
    GrantKeyword(CardKeywordGrantNode),
    /// `exile the spell you cast with N time counters on it. If it doesn't
    /// have suspend, it gains suspend.` (CR 702.62b): the spell the cast
    /// record binds becomes a suspended card.
    SuspendEventSpell {
        time_counters: i64,
    },
    /// `CARDS perpetually CHANGE ...` (Alchemy): characteristic changes of
    /// cards in any zone with the card-identity lifetime
    /// (`digital_card_action.rs`).
    PerpetualChange(PerpetualCardChangeSetNode),
    /// `for each of those cards, pay N life or put the card on top of your
    /// library` (`card_member_payment.rs`): decided card by card.
    PayOrPlaceEach(CardMemberPaymentNode),
    /// `shuffle [your library]` (CR 701.20a).
    Shuffle {
        owner: LocalPlayerReference,
    },
}

/// The shared card operand of an action that reads existing cards without
/// moving them itself (`conjure a duplicate of OPERAND`).
pub(in crate::oracle::canonical) fn recognize_existing_card_operand(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardOperandNode> {
    operand(cursor)
}

fn operand(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CardOperandNode> {
    if let Some(copies) = try_recognize_card_copies(cursor)? {
        return Ok(copies);
    }
    match try_recognize_hidden_card_choice(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            return Ok(CardOperandNode::HiddenChoice(fragment.node));
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {}
    }
    match try_recognize_card_targets_operand(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            return Ok(fragment.node);
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {}
    }
    match try_recognize_card_graveyard_position(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            return Ok(CardOperandNode::GraveyardPosition(fragment.node));
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {}
    }
    match try_recognize_card_library_position(cursor, true) {
        CollectionOperandAttempt::Recognized(fragment) => {
            return Ok(CardOperandNode::LibraryTop(fragment.node));
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {}
    }
    match try_recognize_card_zone_collection(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            return Ok(CardOperandNode::ZoneCollection(fragment.node));
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {}
    }
    if let Some(zone) = try_recognize_definite_zone_cards(cursor)? {
        return Ok(CardOperandNode::ZoneCollection(zone));
    }
    if let Some(predicate) = try_recognize_restated_antecedent(cursor)? {
        return Ok(CardOperandNode::RestatedAntecedent { predicate });
    }
    if let Some(selection) = try_recognize_definite_this_way_cards(cursor)? {
        return Ok(CardOperandNode::Selection(selection));
    }
    // `enchanted creature card`: the card the Aura source is attached to,
    // read through the shared attached-card reference (CR 303.4a); the
    // lowerer reads it as the card that object is.
    if super::attached_object_reference_starts(cursor)
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("card"))
    {
        let role = super::installed_binding_environment(cursor).source_attachment;
        let role = super::recognize_attached_card_reference(cursor, role)?;
        return Ok(CardOperandNode::ObjectAntecedent {
            reference: CardCollectionReferenceNode::Selected,
            object: PermanentEffectReference::Attached(role),
        });
    }
    // `that card` is a nominal anaphor, `it` a bare pronoun: both read the
    // selected card, but only the pronoun may name the spell a preposed
    // cast fact just named (CR 608.2c).
    let nominal = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"));
    // `Copy target spell, then return it to its owner's hand`: a bare `it`
    // naming the program's declared target that need not be a permanent
    // names no card (CR 400.7); the zone action on that object reads it.
    if super::declared_nonpermanent_pronoun_target(cursor).is_some() {
        cursor.enter("collection.reference.declared-nonpermanent-target");
        return Err(
            cursor.fail("a card antecedent, not the declared target that need not be a permanent")
        );
    }
    match try_recognize_card_collection_reference(cursor) {
        CardCollectionReferenceAttempt::Recognized(fragment) => {
            // `the exiled cards not cast this way`: every member of the
            // restated collection minus what a preceding cast cast.
            if matches!(
                fragment.node,
                CardCollectionReferenceNode::Antecedent
                    | CardCollectionReferenceNode::Exiled
                    | CardCollectionReferenceNode::Revealed
            ) && recognize_uncast_relative_clause(cursor)?
            {
                return Ok(CardOperandNode::Selection(CardSelectionOperandNode {
                    quantity: CardSelectionQuantityNode::All { except_cast: true },
                    predicate: None,
                    from: fragment.node,
                    via: None,
                    random: false,
                    slots: None,
                }));
            }
            if let Some(object) = card_pronoun_object_antecedent(cursor, fragment.node, nominal) {
                return Ok(CardOperandNode::ObjectAntecedent {
                    reference: fragment.node,
                    object,
                });
            }
            return Ok(CardOperandNode::Reference(fragment.node));
        }
        CardCollectionReferenceAttempt::FailedCommitted(failure) => return Err(failure),
        CardCollectionReferenceAttempt::NotClaimed
        | CardCollectionReferenceAttempt::RejectedCandidate(_) => {}
    }
    if let Some(object) = demonstrative_permanent_set_antecedent(cursor) {
        return Ok(CardOperandNode::ObjectAntecedent {
            reference: CardCollectionReferenceNode::Antecedent,
            object,
        });
    }
    match try_recognize_card_selection_operand(cursor) {
        CardSelectionOperandAttempt::Recognized(fragment) => {
            Ok(CardOperandNode::Selection(fragment.node))
        }
        CardSelectionOperandAttempt::RejectedCandidate(failure)
        | CardSelectionOperandAttempt::FailedCommitted(failure) => Err(failure),
        CardSelectionOperandAttempt::NotClaimed => {
            Err(cursor.fail("a collection reference or quantified card query"))
        }
    }
}

/// `the cards in|from OWNER ZONE` (`put the cards in your hand on the bottom
/// of your library`, `shuffle the cards from your hand into your library`):
/// the definite plural of a named zone's cards is that zone's whole content,
/// the same collection as `all cards in|from OWNER ZONE`. The shared zone
/// collection reads it over a view of the same tokens whose article is the
/// universal determiner (equal length, indices and spans). `None` consumes
/// nothing: the phrase is not this shape, or the zone reader made no claim.
fn try_recognize_definite_zone_cards(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardZoneCollectionNode>> {
    if !(peek_word(cursor, 0, "the")
        && peek_word(cursor, 1, "cards")
        && (peek_word(cursor, 2, "in") || peek_word(cursor, 2, "from")))
    {
        return Ok(None);
    }
    let start = cursor.position();
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[start].raw = "all".to_string();
    let mut trial = cursor.with_tokens(&view);
    match try_recognize_card_zone_collection(&mut trial) {
        CollectionOperandAttempt::Recognized(fragment) => {
            cursor.enter("card-action.operand.definite-zone-cards");
            cursor.require(
                fragment.node.quantity.is_none(),
                "every card of the named zone",
            )?;
            cursor.advance_to(fragment.end_position)?;
            Ok(Some(fragment.node))
        }
        CollectionOperandAttempt::FailedCommitted(failure) => Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {
            Ok(None)
        }
    }
}

/// `the [QUERY] cards revealed|exiled this way` (`Put the nonland cards
/// revealed this way into your hand`): the definite plural restating the
/// producing collection, the same selection as `all [QUERY] cards VERBed this
/// way`, read by the shared selection operand over a view whose article is
/// the universal determiner. Only a selection that restates its producer
/// (`VERBed this way`) is claimed; `the cards`, `the rest` and `the revealed
/// cards` stay with the collection reference. `None` consumes nothing.
fn try_recognize_definite_this_way_cards(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardSelectionOperandNode>> {
    if !peek_word(cursor, 0, "the") {
        return Ok(None);
    }
    // `cards revealed|exiled this way` inside the current sentence.
    let sentence = cursor.token_slice(cursor.position(), usize::MAX);
    let sentence = &sentence[..sentence
        .iter()
        .position(|token| token.raw == ".")
        .unwrap_or(sentence.len())];
    let restates = sentence.windows(4).any(|words| {
        words[0].raw.eq_ignore_ascii_case("cards")
            && (words[1].raw.eq_ignore_ascii_case("revealed")
                || words[1].raw.eq_ignore_ascii_case("exiled"))
            && words[2].raw.eq_ignore_ascii_case("this")
            && words[3].raw.eq_ignore_ascii_case("way")
    });
    if !restates {
        return Ok(None);
    }
    let start = cursor.position();
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[start].raw = "all".to_string();
    let mut trial = cursor.with_tokens(&view);
    match try_recognize_card_selection_operand(&mut trial) {
        CardSelectionOperandAttempt::Recognized(fragment)
            if matches!(
                fragment.node.quantity,
                CardSelectionQuantityNode::All { .. }
            ) && fragment.node.via.is_some() =>
        {
            cursor.enter("card-action.operand.definite-this-way-cards");
            cursor.advance_to(fragment.end_position)?;
            Ok(Some(fragment.node))
        }
        CardSelectionOperandAttempt::Recognized(_)
        | CardSelectionOperandAttempt::NotClaimed
        | CardSelectionOperandAttempt::RejectedCandidate(_)
        | CardSelectionOperandAttempt::FailedCommitted(_) => Ok(None),
    }
}

/// `those QUERY cards` (`those land cards` after `reveal cards ... until
/// you reveal two land cards`): the plural antecedent restated with the card
/// query that produced it. The lowerer proves the query is exactly that
/// antecedent's filter; the restatement never filters or widens it. `None`
/// consumes nothing (`those cards`, `those exiled cards` and permanent nouns
/// stay with the other readers).
fn try_recognize_restated_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ObjectPredicate>> {
    if !peek_word(cursor, 0, "those")
        || peek_word(cursor, 1, "cards")
        || peek_word(cursor, 1, "exiled")
    {
        return Ok(None);
    }
    let mut trial = cursor.clone();
    trial.enter("card-action.operand.restated-antecedent");
    trial.consume("those")?;
    let Ok(query) = recognize_object_noun_query(&mut trial, ObjectQueryContext::ORDINARY) else {
        return Ok(None);
    };
    let ends_with_card_noun = trial
        .position()
        .checked_sub(1)
        .and_then(|last| trial.token_slice(last, last + 1).first())
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("cards"));
    if !ends_with_card_noun
        || !query.relations().is_empty()
        || !query.predicate().is_in_domain(ObjectKind::Card)
    {
        return Ok(None);
    }
    *cursor = trial;
    Ok(Some(query.predicate().clone()))
}

/// The typed object a card-collection pronoun names through the one binding
/// environment. A singular pronoun reads the shared pronoun resolver (the
/// source, a declared target, the event's object, the card a move put onto
/// the battlefield), else the one permanent an earlier sacrifice put into a
/// graveyard (a card action acts on the card it became, CR 400.7). A plural
/// pronoun reads the declared target set or the created tokens. Every
/// card-collection producer (look, reveal, search, mill, draw) clears these
/// antecedents or is read first by the lowerer, so an observed collection
/// stays the pronoun's nearer antecedent. When the event moved its object
/// into a public zone, the frame's event card answers instead. Nothing is
/// guessed: without such an antecedent the operand stays a collection
/// reference whose lowering requires an observation.
/// `those NOUNs` naming the plural permanent set the preceding action
/// declared (`Choose two target creatures ... Return those creatures to
/// their owners' hands`): the same antecedent as the plural pronoun `them`
/// (`card_pronoun_object_antecedent`), resolved by the shared object-set
/// reference, which proves the stated number and that the nominal follows
/// from the declared selector (CR 608.2c). A set the reference rejects, or
/// a collection rather than a bound set, is left to the other readers.
fn demonstrative_permanent_set_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<PermanentEffectReference> {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("those"))
        || !super::object_set_reference_starts(cursor)
    {
        return None;
    }
    let environment = cursor.binding_environment()?.clone();
    if environment.frame.event_card.is_some() {
        return None;
    }
    let mut trial = cursor.clone();
    match super::recognize_object_set_reference(&mut trial, &environment) {
        // `those creatures` (a declared set) or `those tokens` (the tokens
        // the preceding action created, CR 111.1).
        Ok(super::PermanentOperandNode::BoundReference(
            reference @ (PermanentEffectReference::TargetSet(_)
            | PermanentEffectReference::Observed(
                TypedObservedEventObject::CreatedTokens,
            )),
        )) => {
            *cursor = trial;
            Some(reference)
        }
        _ => None,
    }
}

fn card_pronoun_object_antecedent(
    cursor: &OracleTokenCursor<'_>,
    reference: CardCollectionReferenceNode,
    nominal: bool,
) -> Option<PermanentEffectReference> {
    let installed = cursor.binding_environment()?;
    let nominal_environment;
    let environment = if nominal {
        nominal_environment = super::nominal_anaphor_environment(installed);
        &nominal_environment
    } else {
        installed
    };
    if environment.frame.event_card.is_some() {
        return None;
    }
    match reference {
        CardCollectionReferenceNode::Selected => {
            resolve_pronoun_antecedent(environment)
                .ok()
                // A declared target that need not be a permanent (`counter target
                // spell`) is never a card operand: a spell that left the stack is
                // a new object (CR 400.7).
                .filter(|reference| {
                    !environment.declared_target.as_ref().is_some_and(|target| {
                        *reference == PermanentEffectReference::Target(target.binding)
                    })
                })
                .or_else(|| {
                    environment
                        .result_object
                        .as_ref()
                        .filter(|result| {
                            result.number == GrammaticalNumber::Singular
                                && result.verb == Some(ActionResultVerb::Sacrificed)
                        })
                        .map(ActionResultObject::permanent_reference)
                })
                // `Return target creature card from your graveyard to your
                // hand. If this spell was kicked, instead put that card onto
                // the battlefield`: without a later selected or moved object
                // (the target's own move is the replaced instruction), `that
                // card` names the program's one declared card target (CR
                // 115.1, 608.2c); once moved, that card is a new object the
                // runtime no longer finds (CR 400.7). A bare pronoun does not.
                .or_else(|| {
                    environment
                        .card_target
                        .as_ref()
                        .filter(|target| {
                            nominal
                                && environment.result_object.as_ref().is_none_or(|result| {
                                    result.reference.effect_index <= target.binding.effect_index
                                })
                        })
                        .map(|target| PermanentEffectReference::Target(target.binding))
                })
        }
        CardCollectionReferenceNode::Antecedent => environment
            .objects
            .as_ref()
            .filter(|set| set.number == GrammaticalNumber::Plural)
            .and_then(|set| match &set.denotes {
                ObjectSetDenotation::Bound(reference) => Some(*reference),
                ObjectSetDenotation::Collection { .. } => None,
            }),
        CardCollectionReferenceNode::Remainder
        | CardCollectionReferenceNode::Other
        | CardCollectionReferenceNode::Zone
        | CardCollectionReferenceNode::Exiled
        | CardCollectionReferenceNode::Linked
        | CardCollectionReferenceNode::LinkedOther
        | CardCollectionReferenceNode::LinkedOwned
        | CardCollectionReferenceNode::Revealed => None,
    }
}

/// The subject of a perpetual change (`it perpetually gets +3/+3`): the
/// shared card operand, except that a bare `it` with no nearer antecedent
/// names the program's one declared card target like `that card` does. A
/// perpetual change follows the card into whatever zone the program moved it
/// to (Alchemy perpetual effects), so the declared card is still the one the
/// change reaches (`Return target card from your graveyard to your hand. If
/// it's a creature card, it perpetually gets +3/+3`). An observed collection
/// of the lowered program stays the nearer antecedent
/// (`observed_collection_reading`).
fn perpetual_subject_operand(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CardOperandNode> {
    let start = cursor.position();
    let bare_it = peek_word(cursor, 0, "it");
    let node = operand(cursor)?;
    if !bare_it
        || cursor.position() != start + 1
        || node != CardOperandNode::Reference(CardCollectionReferenceNode::Selected)
    {
        return Ok(node);
    }
    let Some(environment) = cursor.binding_environment() else {
        return Ok(node);
    };
    if environment.frame.event_card.is_some() || environment.object.is_some() {
        return Ok(node);
    }
    let declared_card = environment
        .card_target
        .as_ref()
        .filter(|target| {
            environment
                .result_object
                .as_ref()
                .is_none_or(|result| result.reference.effect_index <= target.binding.effect_index)
        })
        .map(|target| PermanentEffectReference::Target(target.binding));
    Ok(match declared_card {
        Some(object) => CardOperandNode::ObjectAntecedent {
            reference: CardCollectionReferenceNode::Selected,
            object,
        },
        None => node,
    })
}

/// `None` means this child made no claim; candidate failure is transactional at
/// the sequence parent. Ellipsis is admitted only after a preceding move action.
pub(in crate::oracle::canonical) fn recognize_card_action(
    cursor: &mut OracleTokenCursor<'_>,
    move_ellipsis: bool,
    frame: CardActionReadContext<'_>,
) -> MachineResult<Option<CardActionNode>> {
    let supplied_duration = frame.preposed_duration;
    if cursor.peek().is_none() {
        return Ok(None);
    }
    // `target instant card in your graveyard gains flashback until end of
    // turn`: the card operand is the clause subject, read before the verb.
    // Committed once the subject, the `gain` lemma and a cost-keyword name
    // are read; anything else leaves the clause to the other readers.
    match try_recognize_card_keyword_grant(cursor, supplied_duration, operand) {
        CardKeywordGrantAttempt::Recognized(node) => {
            return Ok(Some(CardActionNode::GrantKeyword(node)));
        }
        CardKeywordGrantAttempt::FailedCommitted(failure) => return Err(failure),
        CardKeywordGrantAttempt::NotClaimed => {}
    }
    // `that card perpetually gets +1/+1`, `creature cards in your hand
    // perpetually gain ...`: committed once a card subject and the lifetime
    // adverb are read.
    match try_recognize_perpetual_card_change(cursor, supplied_duration, perpetual_subject_operand)
    {
        PerpetualCardChangeAttempt::Recognized(node) => {
            return Ok(Some(CardActionNode::PerpetualChange(node)));
        }
        PerpetualCardChangeAttempt::FailedCommitted(failure) => return Err(failure),
        PerpetualCardChangeAttempt::NotClaimed => {}
    }
    if let Some(node) = try_recognize_card_member_payment(cursor) {
        return Ok(Some(CardActionNode::PayOrPlaceEach(node)));
    }
    let Some(head) = cursor.peek() else {
        return Ok(None);
    };
    if permission_head_starts(cursor) || imperative_cast_starts(cursor) {
        return recognize_card_permission(cursor, frame, None)
            .map(|node| Some(CardActionNode::Permit(node)));
    }
    if card_copy_starts(cursor) {
        return recognize_card_copy(cursor).map(Some);
    }
    if head.eq_ignore_ascii_case("for") || head.eq_ignore_ascii_case("until") {
        // `For as long as that card remains exiled, you may play it.` /
        // `Until your next end step, you may play those cards.`: a window
        // this child claims only when a complete, comma-closed window is
        // followed by a permission head; every other preposed phrase stays
        // with the sequence's own duration introducer.
        let Some((mut trial, window)) = try_preposed_permission_window(cursor) else {
            return Ok(None);
        };
        cursor.require(
            supplied_duration.is_none(),
            "one preposed window for one permission",
        )?;
        let node =
            recognize_card_permission(&mut trial, frame.without_preposed_duration(), Some(window))?;
        *cursor = trial;
        return Ok(Some(CardActionNode::Permit(node)));
    }
    // `During your next turn, you may play that card.`: claimed only when
    // the complete comma-closed window precedes a permission head; any other
    // `during` phrase continues to the later families unchanged.
    if head.eq_ignore_ascii_case("during")
        && let Some((mut trial, window)) = try_preposed_permission_window(cursor)
    {
        cursor.require(
            supplied_duration.is_none(),
            "one preposed window for one permission",
        )?;
        let node =
            recognize_card_permission(&mut trial, frame.without_preposed_duration(), Some(window))?;
        *cursor = trial;
        return Ok(Some(CardActionNode::Permit(node)));
    }
    if head.eq_ignore_ascii_case("choose")
        || (head.eq_ignore_ascii_case("you")
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("choose")))
    {
        // Only a selection from an observed collection belongs here; every
        // other `choose` domain stays with the choose-instruction frame.
        let mut trial = cursor.clone();
        trial.enter("card-action.choose.verb");
        if head.eq_ignore_ascii_case("you") {
            trial.consume("you")?;
        }
        trial.consume("choose")?;
        // `choose a card at random in your graveyard`, `choose a card at
        // random exiled with this artifact`: the game's pick among a named
        // zone or the source's linked exile, the same hidden-source choice a
        // card operand reads (`exile a card at random from your hand`).
        trial.enter("card-action.choose.hidden");
        match try_recognize_hidden_card_choice(&mut trial) {
            CollectionOperandAttempt::Recognized(fragment) => {
                *cursor = trial;
                return Ok(Some(CardActionNode::ChooseHidden(fragment.node)));
            }
            CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
            CollectionOperandAttempt::NotClaimed
            | CollectionOperandAttempt::RejectedCandidate(_) => {}
        }
        // `choose a face-up artifact card you own in exile`, `choose a
        // creature card in your graveyard`: the controller's choice among
        // the cards of one public zone (CR 400.2).
        trial.enter("card-action.choose.public-zone");
        match try_recognize_public_zone_card_choice(&mut trial) {
            CollectionOperandAttempt::Recognized(fragment) => {
                *cursor = trial;
                return Ok(Some(CardActionNode::ChooseHidden(fragment.node)));
            }
            CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
            CollectionOperandAttempt::NotClaimed
            | CollectionOperandAttempt::RejectedCandidate(_) => {}
        }
        // `choose target artifact card in your graveyard`: a card target
        // declaration; a permanent target stays with the choose frame.
        trial.enter("card-action.choose.target-cards");
        match try_recognize_card_target_operand(&mut trial) {
            CollectionOperandAttempt::Recognized(fragment) => {
                *cursor = trial;
                return Ok(Some(CardActionNode::ChooseTargetCards(fragment.node)));
            }
            CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
            CollectionOperandAttempt::NotClaimed
            | CollectionOperandAttempt::RejectedCandidate(_) => {}
        }
        trial.enter("card-action.choose.selection");
        match try_recognize_card_selection_operand(&mut trial) {
            CardSelectionOperandAttempt::Recognized(fragment) => {
                *cursor = trial;
                return Ok(Some(CardActionNode::Choose(fragment.node)));
            }
            CardSelectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
            CardSelectionOperandAttempt::NotClaimed
            | CardSelectionOperandAttempt::RejectedCandidate(_) => {}
        }
        // `Target opponent chooses one.` (Intuition), `Exile the top three
        // cards of your library. Choose one.`: a bare count closing the
        // sentence names that many members of the observed collection, the
        // elided `of them` (CR 608.2d), as before a destination. A mode
        // count is the modal parent's (`choose one —`); the lowerer proves
        // the observed collection, and fails without one.
        if let Some(count) = super::elided_collection_choice_count(&trial) {
            trial.enter("card-action.choose.elided-collection");
            trial.advance_to(trial.position() + 1)?;
            *cursor = trial;
            return Ok(Some(CardActionNode::Choose(CardSelectionOperandNode {
                quantity: CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                    NumericAtom::Integer(count),
                )),
                predicate: None,
                from: CardCollectionReferenceNode::Antecedent,
                via: None,
                random: false,
                slots: None,
            })));
        }
        // `choose an instant or sorcery card in your graveyard`: a chosen
        // quantity of a named zone's cards, read by the shared zone
        // collection. `all cards in ZONE` chooses nothing and stays unread.
        trial.enter("card-action.choose.zone");
        return match try_recognize_card_zone_collection(&mut trial) {
            CollectionOperandAttempt::Recognized(fragment) if fragment.node.quantity.is_some() => {
                *cursor = trial;
                Ok(Some(CardActionNode::ChooseFromZone(fragment.node)))
            }
            CollectionOperandAttempt::FailedCommitted(failure) => Err(failure),
            CollectionOperandAttempt::Recognized(_)
            | CollectionOperandAttempt::NotClaimed
            | CollectionOperandAttempt::RejectedCandidate(_) => Ok(None),
        };
    }
    if head.eq_ignore_ascii_case("shuffle") {
        cursor.enter("card-action.shuffle");
        cursor.consume("shuffle")?;
        if super::shuffle_object_follows(cursor) {
            // `shuffle OBJECT into LIBRARY` (CR 701.24b): the shared card
            // operand, then the library destination that owns the shuffle.
            cursor.enter("card-action.shuffle.object");
            let cards = operand(cursor)?;
            let destination = super::recognize_shuffle_library_destination(cursor)?;
            return Ok(Some(moved_cards(cursor, cards, destination)));
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
        {
            cursor.consume_phrase(&["your", "library"])?;
        }
        return Ok(Some(CardActionNode::Shuffle {
            owner: LocalPlayerReference::Controller,
        }));
    }
    if head.eq_ignore_ascii_case("look") {
        return recognize_look(cursor).map(Some);
    }
    if is_verb_form(&head, VerbLemma::Reveal, VerbForm::Base) {
        cursor.consume(
            crate::oracle::canonical::automata::verb_entry(VerbLemma::Reveal)
                .surface(VerbForm::Base),
        )?;
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("cards"))
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
        {
            return recognize_reveal_until(cursor, CardCollectionVerb::Revealed, frame).map(Some);
        }
        return operand(cursor).map(|value| Some(CardActionNode::Reveal(value)));
    }
    if is_verb_form(&head, VerbLemma::Exile, VerbForm::Base) {
        cursor.consume(
            crate::oracle::canonical::automata::verb_entry(VerbLemma::Exile)
                .surface(VerbForm::Base),
        )?;
        // `exile cards from the top of your library until you exile ...`:
        // the same until-reader as reveal, with the exile action.
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("cards"))
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
        {
            return recognize_reveal_until(cursor, CardCollectionVerb::Exiled, frame).map(Some);
        }
        let cards = operand(cursor)?;
        let destination = recognize_card_action_destination(cursor, "exile")?;
        return Ok(Some(moved_cards(cursor, cards, destination)));
    }
    let explicit_move = is_verb_form(&head, VerbLemma::Put, VerbForm::Base)
        || is_verb_form(&head, VerbLemma::Return, VerbForm::Base);
    if !explicit_move && !move_ellipsis {
        return Ok(None);
    }
    if explicit_move {
        let verb = head.to_owned();
        cursor.consume(&verb)?;
        // `return to the battlefield all creature cards ...`: a heavy object
        // follows its destination (the same two children, reversed).
        if let Some(destination) = super::try_recognize_preposed_card_move_destination(cursor)? {
            let cards = operand(cursor)?;
            return Ok(Some(moved_cards(cursor, cards, destination)));
        }
    }
    if let Some(origin) = your_commander_move_origin(cursor) {
        // `put your commander into your hand from the command zone` (CR
        // 408.1, 903.3): the origin closes the clause, after the destination.
        cursor.enter("card-action.move.your-commander");
        let predicate = recognize_your_commander(cursor)?;
        let destination = cursor.bounded(origin, |cursor| {
            recognize_card_action_destination(cursor, "put")
        })?;
        cursor.enter("card-action.move.your-commander.destination");
        cursor.require(
            destination.zone == CardZoneName::Hand,
            "your hand as the destination of your commander",
        )?;
        cursor.consume_phrase(&COMMAND_ZONE_ORIGIN)?;
        return Ok(Some(moved_cards(
            cursor,
            CardOperandNode::CommandZone { predicate },
            destination,
        )));
    }
    let cards = operand(cursor)?;
    // `put that card onto the battlefield or into your hand`: the move's
    // destination may be a per-card destination choice (CR 608.2d).
    let destination = super::recognize_card_move_destination_choice(cursor)?;
    Ok(Some(moved_cards(cursor, cards, destination)))
}

/// The transactional outcome of the card-action child (S0, `ChildOutcome`
/// contract): a cast/play frame that proved it owns the clause (its
/// permitted query read `from`, or a tail only it reads follows its cards)
/// returns `FailedCommitted` with its own state, so the sequence parent
/// publishes that failure instead of `effect.start`. Every other failure is
/// a `RejectedCandidate` the parent may replace with another child's
/// reading; `NotClaimed` means no card action starts here.
///
/// The sequence parent (`automata/sequence.rs`) calls it in place of a
/// speculative `recognize_card_action` and commits its attempt frame on
/// `FailedCommitted`.
pub(in crate::oracle::canonical) fn try_recognize_card_action_outcome(
    cursor: &mut OracleTokenCursor<'_>,
    move_ellipsis: bool,
    frame: CardActionReadContext<'_>,
) -> CollectionOperandAttempt<CardActionNode> {
    let mut trial = cursor.clone();
    // A committed lifetime-scoped card clause keeps its own diagnostic: no
    // other reader of the sequence reads a card subject's lifetime adverb.
    if let PerpetualCardChangeAttempt::FailedCommitted(failure) =
        try_recognize_perpetual_card_change(&mut trial.clone(), frame.preposed_duration, operand)
    {
        return CollectionOperandAttempt::FailedCommitted(failure);
    }
    let result = if permission_head_starts(&trial) || imperative_cast_starts(&trial) {
        let mut committed = false;
        match recognize_card_permission_frame(&mut trial, frame, None, &mut committed) {
            Ok(node) => Ok(Some(CardActionNode::Permit(node))),
            Err(failure) if committed => {
                return CollectionOperandAttempt::FailedCommitted(failure);
            }
            Err(failure) => Err(failure),
        }
    } else {
        recognize_card_action(&mut trial, move_ellipsis, frame)
    };
    match result {
        Ok(Some(node)) => {
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Ok(None) => CollectionOperandAttempt::NotClaimed,
        Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
    }
}

const COMMAND_ZONE_ORIGIN: [&str; 4] = ["from", "the", "command", "zone"];

/// The position of `from the command zone` after `your commander` in the
/// clause at the cursor. Lexical lookahead only.
fn your_commander_move_origin(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !your_commander_starts(cursor) {
        return None;
    }
    (2..10)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";"))
        })
        .find(|offset| {
            COMMAND_ZONE_ORIGIN.iter().enumerate().all(|(at, word)| {
                cursor
                    .peek_ahead(offset + at)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            })
        })
        .map(|offset| cursor.position() + offset)
}

/// One card move. A declared target a pronoun puts onto the battlefield
/// (`exile target creature, then return that card to the battlefield`) is
/// the card an earlier action of the program moved out of play: a declared
/// permanent never re-enters the battlefield itself (CR 400.7). The pronoun
/// then names the program's observed card, as a collection reference. A
/// declared card target (`target creature card from your graveyard`, CR
/// 115.1) is no permanent: the card itself enters and keeps its typed
/// reference.
fn moved_cards(
    cursor: &OracleTokenCursor<'_>,
    cards: CardOperandNode,
    destination: CardMoveDestinationNode,
) -> CardActionNode {
    let card_target = cursor
        .binding_environment()
        .and_then(|environment| environment.card_target.as_ref())
        .map(|target| PermanentEffectReference::Target(target.binding));
    let cards = match cards {
        CardOperandNode::ObjectAntecedent {
            reference,
            object:
                object @ (PermanentEffectReference::Target(_) | PermanentEffectReference::TargetSet(_)),
        } if (destination.zone == CardZoneName::Battlefield
            || destination
                .alternatives
                .iter()
                .any(|alternative| alternative.zone == CardZoneName::Battlefield))
            && Some(object) != card_target =>
        {
            CardOperandNode::Reference(reference)
        }
        cards => cards,
    };
    CardActionNode::Move { cards, destination }
}

/// `look at OPERAND`: the shared library-position operand (the controller's
/// or a declared player's library) or the shared zone collection naming a
/// declared player's whole hand. The controller's own library keeps the
/// historical `Look` node; every other owner is a private `LookAt`.
fn recognize_look(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CardActionNode> {
    cursor.enter("card-action.look.source");
    cursor.consume_phrase(&["look", "at"])?;
    // `the top N cards of LIBRARY` or its counted form `N|that many cards
    // from the top of LIBRARY`: one shared library-position operand.
    cursor.enter("card-action.look.library");
    let top = match try_recognize_card_library_position(cursor, true) {
        CollectionOperandAttempt::Recognized(fragment) => Some(fragment.node),
        CollectionOperandAttempt::NotClaimed => None,
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    if let Some(top) = top {
        return Ok(match top.owner {
            CardLibraryOwnerNode::Player(LocalPlayerReference::Controller) => {
                CardActionNode::Look {
                    count: top.count,
                    owner: LocalPlayerReference::Controller,
                }
            }
            _ => CardActionNode::LookAt(CardOperandNode::LibraryTop(top)),
        });
    }
    // `look at target face-down creature` (CR 708.5): a declared face-down
    // permanent the controller looks at. A possessive target head (`target
    // player's hand`) stays with the zone reader below.
    if peek_word(cursor, 0, "target") && !starts_possessive_target_player(cursor) {
        cursor.enter("card-action.look.permanent-target");
        let targets = recognize_target_list(cursor)?;
        cursor.enter("card-action.look.permanent-target.face-down");
        cursor.require(
            !targets.slots.is_empty()
                && targets
                    .slots
                    .iter()
                    .all(|slot| selector_requires_face_down(&slot.selector)),
            "a face-down permanent to look at (a face-up permanent hides nothing, CR 708.5)",
        )?;
        return Ok(CardActionNode::LookAt(CardOperandNode::PermanentTargets(
            targets,
        )));
    }
    cursor.enter("card-action.look.zone");
    if let Some(player) = try_recognize_bound_possessive_player(cursor)? {
        // `look at that player's|defending player's hand`: the whole hand of
        // the player the binding environment names (CR 401.2, 402.3).
        cursor.enter("card-action.look.bound-hand");
        let zone = recognize_card_zone_atom(cursor)?;
        cursor.require(
            zone == CardZoneName::Hand,
            "a bound player's hand to look at",
        )?;
        return Ok(CardActionNode::LookAt(CardOperandNode::ZoneCollection(
            CardZoneCollectionNode {
                zone,
                owner: CardZoneOwnerNode::Player(LocalPlayerReference::Bound(player)),
                predicate: None,
                quantity: None,
                additional_zones: Vec::new(),
                drawn_this_turn: false,
                except_end: None,
            },
        )));
    }
    // `[all] QUERY cards in target player's hand`, or the definite plural
    // `the QUERY cards in ...` naming the same cards: the shared zone
    // collection. Anything else is the shared card operand (`those cards`,
    // `the exiled cards`, `it`): cards the program already bound.
    let cards = match try_recognize_definite_zone_query(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => {
            CardOperandNode::ZoneCollection(fragment.node)
        }
        CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {
            cursor.enter("card-action.look.bound-cards");
            operand(cursor)?
        }
    };
    cursor.enter("card-action.look.cards");
    match &cards {
        // A hand is hidden to every other player (CR 402.3): the look names
        // another player's whole hand or the cards of it matching a query.
        CardOperandNode::ZoneCollection(zone) => cursor.require(
            zone.zone == CardZoneName::Hand
                && zone.additional_zones.is_empty()
                && zone.quantity.is_none()
                && (matches!(zone.owner, CardZoneOwnerNode::TargetPlayer(_))
                    || (zone.predicate.is_some()
                        && matches!(
                            zone.owner,
                            CardZoneOwnerNode::Player(LocalPlayerReference::Bound(_))
                        ))),
            "a targeted or bound player's hand, whole or filtered by a card query",
        )?,
        // Cards an earlier action of the program bound (CR 608.2c).
        CardOperandNode::Reference(reference) => cursor.require(
            *reference != CardCollectionReferenceNode::Zone,
            "bound cards to look at, not a zone",
        )?,
        CardOperandNode::ObjectAntecedent { .. }
        | CardOperandNode::Selection(_)
        | CardOperandNode::RestatedAntecedent { .. } => {}
        // `look at a card at random in target player's hand` (CR 402.3,
        // 608.2d): the shared random pick from a hidden zone, then a look
        // at the picked cards. A public zone hides nothing to look at.
        CardOperandNode::HiddenChoice(choice) => cursor.require(
            choice.random
                && matches!(
                    choice.source,
                    HiddenCardSourceNode::Zone {
                        zone: CardZoneName::Hand | CardZoneName::Library,
                        ..
                    }
                ),
            "cards picked at random from a hand or library to look at",
        )?,
        _ => {
            return Err(cursor
                .fail("the top cards of a library, a player's hand, or cards the program bound"));
        }
    }
    Ok(CardActionNode::LookAt(cards))
}

/// The shared zone collection, also under the definite article (`the
/// creature cards in target opponent's hand`): the definite plural of a
/// zone query names every matching card, the same collection as `all
/// QUERY cards in ZONE`, read over a view of the same tokens whose article
/// is the universal determiner (equal length, indices and spans).
fn try_recognize_definite_zone_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<CardZoneCollectionNode> {
    if !peek_word(cursor, 0, "the") || peek_word(cursor, 1, "top") {
        return try_recognize_card_zone_collection(cursor);
    }
    let start = cursor.position();
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[start].raw = "all".to_string();
    let mut trial = cursor.with_tokens(&view);
    match try_recognize_card_zone_collection(&mut trial) {
        CollectionOperandAttempt::Recognized(fragment) => {
            if let Err(failure) = cursor.advance_to(fragment.end_position) {
                return CollectionOperandAttempt::FailedCommitted(failure);
            }
            CollectionOperandAttempt::Recognized(fragment)
        }
        // The view's determiner is not the text: a failure at it names
        // the article as written (`the`), never the substituted `all`.
        CollectionOperandAttempt::FailedCommitted(mut failure)
        | CollectionOperandAttempt::RejectedCandidate(mut failure) => {
            if failure.token_index == start {
                failure.actual = cursor
                    .token_slice(0, usize::MAX)
                    .get(start)
                    .map(|token| token.raw.clone());
            }
            CollectionOperandAttempt::RejectedCandidate(failure)
        }
        CollectionOperandAttempt::NotClaimed => CollectionOperandAttempt::NotClaimed,
    }
}

/// Whether every object a predicate admits is face down: the face-down
/// status (CR 708.2) is a conjunct of each branch. Shared by the look
/// action and the any-time look permission.
pub(in crate::oracle::canonical) fn predicate_requires_face_down(
    predicate: &ObjectPredicate,
) -> bool {
    match predicate {
        ObjectPredicate::Designation(PermanentDesignation::FaceDown) => true,
        ObjectPredicate::Intersection(operands) => {
            operands.iter().any(predicate_requires_face_down)
        }
        ObjectPredicate::Union(operands) => {
            !operands.is_empty() && operands.iter().all(predicate_requires_face_down)
        }
        _ => false,
    }
}

/// Whether every permanent a target selector admits is face down.
fn selector_requires_face_down(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate_requires_face_down(predicate)
        }
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(selector_requires_face_down)
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
    }
}

/// `that player's` / `defending player's`: the shared bound-player
/// resolver reads the possessive as its player head over a view of the same
/// tokens whose possessive role word is the plain noun (equal length,
/// indices and spans). `None` consumes nothing.
pub(in crate::oracle::canonical) fn try_recognize_bound_possessive_player(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<BoundPlayerReference>> {
    let possessive = cursor.peek_ahead(1).is_some_and(|raw| {
        raw.eq_ignore_ascii_case("player's") || raw.eq_ignore_ascii_case("player\u{2019}s")
    });
    // `its controller's|owner's` (CR 108.3, 109.4): the player related to
    // the object the binding environment names, read by the same resolver
    // over a view whose possessive relation word is the plain noun.
    let relation = peek_word(cursor, 0, "its")
        .then(|| cursor.peek_ahead(1))
        .flatten()
        .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase())
        .and_then(|raw| match raw.as_str() {
            "controller's" => Some("controller"),
            "owner's" => Some("owner"),
            _ => None,
        });
    if let Some(relation) = relation {
        let environment = cursor
            .binding_environment()
            .cloned()
            .ok_or_else(|| cursor.fail("a binding environment naming the possessive object"))?;
        let start = cursor.position();
        let mut view = cursor.token_slice(0, usize::MAX).to_vec();
        view[start + 1].raw = relation.to_string();
        let mut trial = cursor.with_tokens(&view);
        let player = recognize_bound_player_reference(&mut trial, &environment)?;
        cursor.require(
            trial.position() == start + 2
                && matches!(player, BoundPlayerReference::ObjectRelation { .. }),
            "`its controller's` or `its owner's` naming one bound object's player",
        )?;
        cursor.advance_to(start + 2)?;
        return Ok(Some(player));
    }
    if !(possessive && (peek_word(cursor, 0, "that") || peek_word(cursor, 0, "defending"))) {
        return Ok(None);
    }
    let environment = cursor
        .binding_environment()
        .cloned()
        .ok_or_else(|| cursor.fail("a binding environment naming the possessive player"))?;
    let start = cursor.position();
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[start + 1].raw = "player".to_string();
    let mut trial = cursor.with_tokens(&view);
    let player = recognize_bound_player_reference(&mut trial, &environment)?;
    cursor.require(
        trial.position() == start + 2,
        "a possessive player head of two words",
    )?;
    cursor.advance_to(start + 2)?;
    Ok(Some(player))
}

fn peek_word(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// `from outside the game` at the cursor (CR 400.11a). Pure lookahead,
/// shared by every card operand whose origin is outside the game.
fn outside_game_origin_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "from")
        && peek_word(cursor, 1, "outside")
        && peek_word(cursor, 2, "the")
        && peek_word(cursor, 3, "game")
}

fn consume_outside_game_origin(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.consume_phrase(&["from", "outside", "the", "game"])
}

/// The one ownership reading of an outside-the-game origin (CR 400.11a):
/// outside the game is the acting player's sideboard, which holds only
/// cards they own. `you own` restates the rule; no stated owner means the
/// same cards. Another owner, or a control relation, names no sideboard.
fn outside_game_owned_query(
    cursor: &mut OracleTokenCursor<'_>,
    query: RecognizedObjectQuery,
) -> MachineResult<RelatedObjectQueryNode> {
    let related = query.into_related_query(cursor)?;
    cursor.require(
        related.objects.controller.is_none()
            && matches!(
                related.ownership,
                None | Some(ObjectOwnershipScope::AbilityController)
            ),
        "cards `you own` (or no stated owner) from outside the game",
    )?;
    Ok(related)
}

/// `you may play|cast`: the head of a card permission. Pure lookahead.
fn permission_head_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "you")
        && peek_word(cursor, 1, "may")
        && (peek_word(cursor, 2, "play")
            || peek_word(cursor, 2, "cast")
            || look_permission_head_at(cursor, 2))
}

/// `look at and play|cast` or `look at` a bound card reference (`it`, `them`,
/// `that card`, `those cards`, `the exiled card(s)`) at `offset`: the look
/// permission heads. Pure lookahead; the frame commits only once its window
/// is read, so a look without one stays with the other readers.
fn look_permission_head_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let at = |delta: usize, word: &str| peek_word(cursor, offset + delta, word);
    at(0, "look")
        && at(1, "at")
        && ((at(2, "and") && (at(3, "play") || at(3, "cast")))
            || at(2, "it")
            || at(2, "them")
            || (at(2, "that") && at(3, "card"))
            || (at(2, "those") && at(3, "cards"))
            || (at(2, "the") && at(3, "exiled")))
}

/// An imperative `cast` at the clause head (CR 608.2g: the player casts
/// the cards while the effect resolves, if able). Pure lookahead; the
/// static `cast this spell only ...` restriction never reaches an effect
/// program, and `cast spells ... as though they had flash` is a player rule
/// that fails at its operand.
fn imperative_cast_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "cast")
}

/// Whether the shared card operand names cards the copy verb reads (CR
/// 707.12): a card reference (`it`, `that card`, `the exiled card`, `those
/// cards`), a selection among observed or linked cards (`a card exiled with
/// this artifact`, `each card exiled with this enchantment`) or a pronoun
/// with a typed card antecedent. Declared targets, zone queries and hidden
/// choices have no card-copy reading here.
fn copied_card_operand(operand: &CardOperandNode) -> bool {
    matches!(
        operand,
        CardOperandNode::Reference(_)
            | CardOperandNode::Selection(_)
            | CardOperandNode::ObjectAntecedent { .. }
    )
}

/// `copy CARD` over the shared card operand (`copied_card_operand`). A
/// stack object (`copy target spell`, `copy that spell`, `copy it` naming
/// the cast spell of the event) stays with the stack-copy frame. Pure
/// lookahead.
fn card_copy_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !peek_word(cursor, 0, "copy") || super::copy_stack_object_starts(cursor) {
        return false;
    }
    let mut trial = cursor.clone();
    if trial.consume("copy").is_err() {
        return false;
    }
    operand(&mut trial).is_ok_and(|operand| copied_card_operand(&operand))
}

/// `copy CARD [twice|thrice|N times]` (CR 707.12). The copy exists only to
/// be cast: the next instruction must cast `the copy` / `the copies`
/// (CR 707.10a makes an uncast card copy cease to exist), so a copy that
/// nothing casts is an explicit failure here, never a dangling object.
fn recognize_card_copy(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CardActionNode> {
    cursor.enter("card-action.copy.verb");
    cursor.consume("copy")?;
    cursor.enter("card-action.copy.card");
    let cards = operand(cursor)?;
    cursor.require(
        copied_card_operand(&cards),
        "a bound card or a selection of observed cards to copy (it, that card, the exiled card, a card exiled with this)",
    )?;
    // `copy the exiled card` names one card (CR 707.12); the plural `the
    // exiled cards` is no single copied object, whichever exile it names.
    if cards == CardOperandNode::Reference(CardCollectionReferenceNode::Exiled) {
        cursor.enter("card-action.copy.exiled-number");
        let last = cursor.position().saturating_sub(1);
        cursor.require(
            cursor
                .token_slice(last, last + 1)
                .first()
                .is_some_and(|token| token.raw.eq_ignore_ascii_case("card")),
            "the singular `the exiled card` as the copied card",
        )?;
    }
    cursor.enter("card-action.copy.count");
    let count = recognize_repetition_count(cursor)?;
    cursor.enter("card-action.copy.cast-follows");
    cursor.require(
        copy_cast_follows(cursor),
        "an instruction casting the copy right after the copy (CR 707.12)",
    )?;
    Ok(CardActionNode::Copy { cards, count })
}

/// `once` or the shared repetition adjunct (`twice`, `thrice`, `N times`)
/// after an action; absent means one performance. The adjunct reads its
/// amount in a view that ends before `times`, which the shared arithmetic
/// would otherwise read as multiplication.
fn recognize_repetition_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    if peek_word(cursor, 0, "once") {
        cursor.consume("once")?;
        return Ok(NumericExpression::from(1));
    }
    if !super::repetition_adjunct_starts(cursor) {
        return Ok(NumericExpression::from(1));
    }
    let count = super::recognize_repetition_adjunct(cursor)?;
    if let NumericExpression::Atom(NumericAtom::Integer(value)) = &count {
        cursor.enter("card-action.repetition.count");
        cursor.require(*value > 0, "a positive repetition count")?;
    }
    Ok(count)
}

/// Whether the next instruction casts `the copy` / `the copies`: after the
/// sentence end or a coordinator, an optional `you may`, then `cast the
/// copy|copies` or `cast any number of the copies`. After an optional copy
/// (`You may copy the exiled card.`) the cast is the body of its `If you
/// do,` outcome, which runs only when the copy was made. Pure lookahead.
fn copy_cast_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 0;
    if peek_word(cursor, offset, ",") {
        offset += 1;
    }
    if peek_word(cursor, offset, ".")
        || peek_word(cursor, offset, "then")
        || peek_word(cursor, offset, "and")
    {
        offset += 1;
    } else if offset == 0 {
        return false;
    }
    if peek_word(cursor, offset, "if")
        && peek_word(cursor, offset + 1, "you")
        && peek_word(cursor, offset + 2, "do")
        && peek_word(cursor, offset + 3, ",")
    {
        offset += 4;
    }
    // The producing sentence of an outcome block is read on its own bounded
    // range (`You may copy the exiled card.`): its `If you do,` body owns
    // the cast, and the outcome lowering proves that body casts the copy.
    if offset > 0 && peek_word(cursor, offset - 1, ".") && cursor.peek_ahead(offset).is_none() {
        return true;
    }
    if peek_word(cursor, offset, "then") {
        offset += 1;
    }
    if peek_word(cursor, offset, "you") && peek_word(cursor, offset + 1, "may") {
        offset += 2;
    }
    if !peek_word(cursor, offset, "cast") {
        return false;
    }
    offset += 1;
    if peek_word(cursor, offset, "any")
        && peek_word(cursor, offset + 1, "number")
        && peek_word(cursor, offset + 2, "of")
    {
        offset += 3;
    }
    peek_word(cursor, offset, "the")
        && (peek_word(cursor, offset + 1, "copy") || peek_word(cursor, offset + 1, "copies"))
}

/// `the copy` / `the copies` / `any number of the copies` (CR 707.12a: each
/// copy is cast or not individually). `None` consumes nothing.
fn try_recognize_card_copies(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardOperandNode>> {
    let (width, plural) = if peek_word(cursor, 0, "the") && peek_word(cursor, 1, "copy") {
        (2, false)
    } else if peek_word(cursor, 0, "the") && peek_word(cursor, 1, "copies") {
        (2, true)
    } else if peek_word(cursor, 0, "any")
        && peek_word(cursor, 1, "number")
        && peek_word(cursor, 2, "of")
        && peek_word(cursor, 3, "the")
        && peek_word(cursor, 4, "copies")
    {
        (5, true)
    } else {
        return Ok(None);
    };
    cursor.enter("card-action.copies");
    cursor.advance_to(cursor.position() + width)?;
    Ok(Some(CardOperandNode::CardCopies { plural }))
}

/// Lexical signal of a hidden-zone choice in the current clause: `outside
/// the game` or `at random` before the sentence end. Pure lookahead.
fn hidden_choice_signal(cursor: &OracleTokenCursor<'_>) -> bool {
    (0..16)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| raw != "." && raw != ";")
        })
        .any(|offset| {
            (peek_word(cursor, offset, "outside")
                && peek_word(cursor, offset + 1, "the")
                && peek_word(cursor, offset + 2, "game"))
                || (peek_word(cursor, offset, "at") && peek_word(cursor, offset + 1, "random"))
                // `a random creature card`: the selection mode written as
                // an adjective of the determiner.
                || (offset > 0 && peek_word(cursor, offset, "random"))
        })
}

/// `QUANTITY PREDICATE card(s) you own from outside the game` (CR 400.11a)
/// or `QUANTITY PREDICATE card(s) at random from ZONE`: the shared object
/// noun phrase in the card domain, then the source. The phrase is committed
/// at its source (`from outside the game`, `at random from`).
fn try_recognize_hidden_card_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<HiddenCardChoiceNode> {
    if !hidden_choice_signal(cursor) {
        return CollectionOperandAttempt::NotClaimed;
    }
    let mut trial = cursor.clone();
    let mut committed = false;
    let result = (|| -> MachineResult<HiddenCardChoiceNode> {
        trial.enter("card-action.hidden-choice.cards");
        let phrase = recognize_object_noun_phrase(
            &mut trial,
            ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card]).allowing_random(),
        )?;
        let quantity = match &phrase.determiner {
            Some(ObjectDeterminer::Chosen {
                quantity,
                another: false,
            }) => match quantity {
                ChosenObjectQuantity::Exactly(count) => {
                    CardSelectionQuantityNode::Exactly(count.clone())
                }
                ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count.clone()),
                ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
            },
            _ => {
                return Err(trial
                    .fail("a chosen quantity of cards (`a`, `N`, `up to N` or `any number of`)"));
            }
        };
        trial.require(
            !phrase.exclude_source && phrase.domain == Some(ObjectKind::Card),
            "a card-domain query without a source exclusion",
        )?;
        // `a random creature card from your library` (CR 608.2d): the random
        // selection mode as a determiner adjective, the same pick (and the
        // same node) as the postfix `at random`. The origin is the shared
        // one-owner zone, the source's linked exile or outside the game.
        if phrase.random {
            trial.enter("card-action.hidden-choice.random-determiner");
            trial.require(
                !(peek_word(&trial, 0, "at") && peek_word(&trial, 1, "random")),
                "one random selection mode, not `random` and `at random`",
            )?;
            if !outside_game_origin_starts(&trial) {
                trial.require(
                    phrase.query.relations().is_empty(),
                    "no player relation on cards chosen at random from a zone",
                )?;
                let predicate = phrase.query.predicate().clone();
                let relative = (peek_word(&trial, 0, "that")
                    && (peek_word(&trial, 1, "was") || peek_word(&trial, 1, "were")))
                .then_some(2)
                .unwrap_or(0);
                if peek_word(&trial, relative, "exiled") && peek_word(&trial, relative + 1, "with")
                {
                    trial.enter("card-action.hidden-choice.random-determiner.linked-exile");
                    trial.advance_to(trial.position() + relative)?;
                    committed = true;
                    super::recognize_card_location(&mut trial)?;
                    return Ok(HiddenCardChoiceNode {
                        quantity,
                        predicate,
                        source: HiddenCardSourceNode::LinkedExile,
                        random: true,
                    });
                }
                trial.enter("card-action.hidden-choice.random-determiner.zone");
                let relation = trial
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("from") || raw.eq_ignore_ascii_case("in")
                    })
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        trial.fail("`from|in ZONE` or `exiled with SOURCE` after a random card")
                    })?;
                trial.consume(&relation)?;
                committed = true;
                let (zone, owner) = random_choice_zone(&mut trial)?;
                return Ok(HiddenCardChoiceNode {
                    quantity,
                    predicate,
                    source: HiddenCardSourceNode::Zone { zone, owner },
                    random: true,
                });
            }
        }
        // `a permanent card from your graveyard at random` (CR 608.2d): the
        // zone first, then the shared postfix selection method. The same
        // random pick among one zone as `at random from ZONE`.
        if postfix_random_zone_choice_starts(&trial) {
            trial.enter("card-action.hidden-choice.postfix-random");
            trial.require(
                phrase.query.relations().is_empty(),
                "no player relation on cards chosen at random from a zone",
            )?;
            let predicate = phrase.query.predicate().clone();
            let relation = trial.peek().unwrap_or("from").to_owned();
            trial.consume(&relation)?;
            committed = true;
            let (zone, owner) = random_choice_zone(&mut trial)?;
            let method = recognize_postfix_selection_method(&mut trial)?;
            trial.require(
                method == CollectionSelectionMethod::Random,
                "`at random` after the zone of a random card choice",
            )?;
            return Ok(HiddenCardChoiceNode {
                quantity,
                predicate,
                source: HiddenCardSourceNode::Zone { zone, owner },
                random: true,
            });
        }
        if peek_word(&trial, 0, "at") && peek_word(&trial, 1, "random") {
            trial.enter("card-action.hidden-choice.random");
            trial.consume_phrase(&["at", "random"])?;
            trial.require(
                phrase.query.relations().is_empty(),
                "no player relation on cards chosen at random from a zone",
            )?;
            let predicate = phrase.query.predicate().clone();
            // `[that was|that were] exiled with SOURCE` (CR 607.2a): the
            // source's linked exile, read by the shared location tail.
            let relative = (peek_word(&trial, 0, "that")
                && (peek_word(&trial, 1, "was") || peek_word(&trial, 1, "were")))
            .then_some(2)
            .unwrap_or(0);
            if peek_word(&trial, relative, "exiled") && peek_word(&trial, relative + 1, "with") {
                trial.enter("card-action.hidden-choice.random.linked-exile");
                trial.advance_to(trial.position() + relative)?;
                committed = true;
                super::recognize_card_location(&mut trial)?;
                return Ok(HiddenCardChoiceNode {
                    quantity,
                    predicate,
                    source: HiddenCardSourceNode::LinkedExile,
                    random: true,
                });
            }
            // `at random from|in ZONE`: one zone of one owner. A random pick
            // with no zone (`choose a card at random.`) names no candidates
            // and fails here.
            trial.enter("card-action.hidden-choice.random.zone");
            let relation = trial
                .peek()
                .filter(|raw| raw.eq_ignore_ascii_case("from") || raw.eq_ignore_ascii_case("in"))
                .map(str::to_owned)
                .ok_or_else(|| {
                    trial.fail("`from|in ZONE` or `exiled with SOURCE` after `at random`")
                })?;
            trial.consume(&relation)?;
            committed = true;
            let (zone, owner) = random_choice_zone(&mut trial)?;
            return Ok(HiddenCardChoiceNode {
                quantity,
                predicate,
                source: HiddenCardSourceNode::Zone { zone, owner },
                random: true,
            });
        }
        trial.enter("card-action.hidden-choice.outside-game");
        let phrase_random = phrase.random;
        consume_outside_game_origin(&mut trial)?;
        committed = true;
        trial.enter("card-action.hidden-choice.outside-game.owner");
        let related = outside_game_owned_query(&mut trial, phrase.query)?;
        Ok(HiddenCardChoiceNode {
            quantity,
            predicate: related.objects.predicate,
            source: HiddenCardSourceNode::OutsideGame,
            random: phrase_random,
        })
    })();
    match result {
        Ok(node) => {
            trial.enter("card-action.hidden-choice.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(failure) if committed => CollectionOperandAttempt::FailedCommitted(failure),
        Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
    }
}

/// The chosen quantity a chosen determiner states, `None` for any other.
fn chosen_card_quantity(
    determiner: &Option<ObjectDeterminer>,
) -> Option<CardSelectionQuantityNode> {
    match determiner {
        Some(ObjectDeterminer::Chosen {
            quantity,
            another: false,
        }) => Some(match quantity {
            ChosenObjectQuantity::Exactly(count) => {
                CardSelectionQuantityNode::Exactly(count.clone())
            }
            ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count.clone()),
            ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
        }),
        _ => None,
    }
}

/// `a|N|up to N exiled QUERY` with `exiled` not opening a linked-exile tail
/// (`exiled with`). Pure lookahead through the shared determiner reader.
fn exiled_card_adjective_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut probe = cursor.clone();
    recognize_object_determiner(&mut probe)
        .is_ok_and(|determiner| chosen_card_quantity(&determiner).is_some())
        && peek_word(&probe, 0, "exiled")
        && !peek_word(&probe, 1, "with")
}

/// `a|N|up to N exiled QUERY OWNERSHIP`: the cards in exile (CR 406.1) a
/// choice reads, narrowed by the shared query and its owner relation.
/// Committed at the `exiled` participle.
fn recognize_exiled_card_choice(
    cursor: &mut OracleTokenCursor<'_>,
    committed: &mut bool,
) -> MachineResult<HiddenCardChoiceNode> {
    cursor.enter("card-action.public-zone-choice.exiled");
    let determiner = recognize_object_determiner(cursor)?;
    let quantity = cursor.require_value(
        chosen_card_quantity(&determiner),
        "a chosen quantity of exiled cards",
    )?;
    cursor.consume("exiled")?;
    *committed = true;
    cursor.enter("card-action.public-zone-choice.exiled.query");
    let query = recognize_object_noun_query(cursor, ObjectQueryContext::ORDINARY)?;
    cursor.require(
        infer_noun_phrase_domain(&query, &[ObjectKind::Card]) == Some(ObjectKind::Card),
        "a card query after `exiled`",
    )?;
    exiled_cards_by_owner(cursor, query, quantity)
}

/// Exiled cards narrowed by their owners (CR 406.1: exile is one shared
/// zone, read here as each owner's exiled cards): `you own` names the
/// controller's, `an opponent owns` every opponent's. A controller relation
/// is refused: a card in exile has none (CR 108.4a).
fn exiled_cards_by_owner(
    cursor: &mut OracleTokenCursor<'_>,
    query: RecognizedObjectQuery,
    quantity: CardSelectionQuantityNode,
) -> MachineResult<HiddenCardChoiceNode> {
    cursor.enter("card-action.public-zone-choice.exile.owner");
    let related = query.into_related_query(cursor)?;
    cursor.require(
        related.objects.controller.is_none(),
        "no controller of a card in exile (CR 108.4a)",
    )?;
    let owner = match related.ownership {
        Some(ObjectOwnershipScope::AbilityController) => {
            CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
        }
        Some(ObjectOwnershipScope::OpponentOfAbilityController) => {
            CardZoneOwnerNode::Players(PlayerSetReferenceNode::OpponentsOfAbilityController)
        }
        _ => {
            return Err(cursor.fail(
                "exiled cards `you own` or `an opponent owns`: exile is one shared zone, \
                 read by owner (CR 406.1)",
            ));
        }
    };
    Ok(HiddenCardChoiceNode {
        quantity,
        predicate: related.objects.predicate,
        source: HiddenCardSourceNode::Zone {
            zone: CardZoneName::Exile,
            owner,
        },
        random: false,
    })
}

/// `in exile` or `in OWNER graveyard` at the cursor, read by the shared
/// owned-zone reader. Pure lookahead.
fn public_choice_zone_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !peek_word(cursor, 0, "in") {
        return false;
    }
    if peek_word(cursor, 1, "exile") {
        return true;
    }
    let mut probe = cursor.clone();
    probe.consume("in").is_ok()
        && recognize_owned_zone_union(&mut probe).is_ok_and(|(owner, zone, additional)| {
            zone == CardZoneName::Graveyard
                && additional.is_empty()
                && !matches!(owner, CardZoneOwnerNode::Players(_))
        })
}

/// `QUANTITY PREDICATE card(s) you own in exile` or `QUANTITY PREDICATE
/// card(s) in OWNER graveyard`: the choosing player's own pick among the
/// cards of one public zone (CR 400.2). Exile is one shared zone (CR
/// 406.1), so its cards are narrowed by the owner relation `you own`; a
/// graveyard names its owner. The shared object noun phrase keeps every
/// characteristic, including `face-up` (CR 406.3). Committed at `in`.
fn try_recognize_public_zone_card_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> CollectionOperandAttempt<HiddenCardChoiceNode> {
    let mut trial = cursor.clone();
    let mut committed = false;
    // `an exiled card an opponent owns`: the prenominal participle names
    // the same exile zone as a trailing `in exile` (CR 406.1).
    if exiled_card_adjective_starts(&trial) {
        let result = recognize_exiled_card_choice(&mut trial, &mut committed);
        return match result {
            Ok(node) => {
                trial.enter("card-action.public-zone-choice.complete");
                let end_position = trial.position();
                *cursor = trial;
                CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
                    node,
                    end_position,
                })
            }
            Err(failure) if committed => CollectionOperandAttempt::FailedCommitted(failure),
            Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
        };
    }
    let result = (|| -> MachineResult<HiddenCardChoiceNode> {
        trial.enter("card-action.public-zone-choice.cards");
        let phrase = recognize_object_noun_phrase(
            &mut trial,
            ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card]),
        )?;
        let quantity = match &phrase.determiner {
            Some(ObjectDeterminer::Chosen {
                quantity,
                another: false,
            }) => match quantity {
                ChosenObjectQuantity::Exactly(count) => {
                    CardSelectionQuantityNode::Exactly(count.clone())
                }
                ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count.clone()),
                ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
            },
            _ => {
                return Err(trial
                    .fail("a chosen quantity of cards (`a`, `N`, `up to N` or `any number of`)"));
            }
        };
        trial.require(
            !phrase.exclude_source && !phrase.random && phrase.domain == Some(ObjectKind::Card),
            "a card-domain query without a source exclusion or random pick",
        )?;
        // Committed only at a public zone this frame reads: a choice in a
        // hand or library stays with the other card-choice readers.
        trial.require(
            public_choice_zone_starts(&trial),
            "`in exile` or `in OWNER graveyard` after the chosen cards",
        )?;
        trial.consume("in")?;
        committed = true;
        if peek_word(&trial, 0, "exile") {
            trial.enter("card-action.public-zone-choice.exile");
            trial.consume("exile")?;
            return exiled_cards_by_owner(&mut trial, phrase.query, quantity);
        }
        trial.enter("card-action.public-zone-choice.graveyard");
        trial.require(
            phrase.query.relations().is_empty(),
            "no player relation on cards of a named graveyard",
        )?;
        let predicate = phrase.query.predicate().clone();
        let (owner, zone, additional) = recognize_owned_zone_union(&mut trial)?;
        trial.require(
            zone == CardZoneName::Graveyard
                && additional.is_empty()
                && !matches!(owner, CardZoneOwnerNode::Players(_)),
            "one player's graveyard, or exile, as the public zone of a chosen card",
        )?;
        Ok(HiddenCardChoiceNode {
            quantity,
            predicate,
            source: HiddenCardSourceNode::Zone { zone, owner },
            random: false,
        })
    })();
    match result {
        Ok(node) => {
            trial.enter("card-action.public-zone-choice.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(failure) if committed => CollectionOperandAttempt::FailedCommitted(failure),
        Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
    }
}

/// `from|in ZONE at random` right after a card query: the zone of a random
/// pick written before its selection method. Pure lookahead through the
/// shared origin reader, so a `from` it does not read stays unclaimed.
fn postfix_random_zone_choice_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !(peek_word(cursor, 0, "from") || peek_word(cursor, 0, "in")) {
        return false;
    }
    let mut probe = cursor.clone();
    let relation = probe.peek().unwrap_or("from").to_owned();
    probe.consume(&relation).is_ok()
        && random_choice_zone(&mut probe).is_ok()
        && peek_word(&probe, 0, "at")
        && peek_word(&probe, 1, "random")
}

/// The one zone of one owner a random card choice picks from (CR 400.1):
/// a hand, graveyard or library, read by the shared card-origin reader.
fn random_choice_zone(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(CardZoneName, CardZoneOwnerNode)> {
    let (owner, zone, additional) = recognize_owned_zone_union(cursor)?;
    cursor.require(
        additional.is_empty(),
        "one hand, graveyard or library to choose from at random",
    )?;
    cursor.require(
        matches!(
            zone,
            CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Library
        ),
        "a hand, graveyard or library to choose from at random",
    )?;
    Ok((zone, owner))
}

/// A preposed `WINDOW,` followed by a permission head, on a trial cursor.
fn try_preposed_permission_window<'a>(
    cursor: &OracleTokenCursor<'a>,
) -> Option<(OracleTokenCursor<'a>, CardPermissionWindowNode)> {
    let mut trial = cursor.clone();
    let window = if peek_word(&trial, 0, "for") {
        recognize_exiled_window(&mut trial).ok()?
    } else if peek_word(&trial, 0, "during") {
        recognize_during_next_turn_window(&mut trial).ok()?
    } else if next_upkeep_window_starts(&trial) {
        recognize_next_upkeep_window(&mut trial).ok()?
    } else if peek_word(&trial, 1, "your") {
        recognize_next_end_step_window(&mut trial).ok()?
    } else {
        return None;
    };
    trial.consume(",").ok()?;
    (permission_head_starts(&trial) || owner_permission_head_starts(&trial))
        .then_some((trial, window))
}

/// `its owner may play|cast`: a permission granted to the owner of the
/// permitted card. Pure lookahead.
fn owner_permission_head_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "its")
        && peek_word(cursor, 1, "owner")
        && peek_word(cursor, 2, "may")
        && (peek_word(cursor, 3, "play") || peek_word(cursor, 3, "cast"))
}

/// `for as long as it|they|that card|those cards|the exiled card(s)
/// remain(s) exiled`. The subject restates the permitted cards; the window
/// applies to each permitted card separately.
fn recognize_exiled_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPermissionWindowNode> {
    cursor.enter("card-action.permit.window.while-exiled");
    cursor.consume_phrase(&["for", "as", "long", "as"])?;
    cursor.enter("card-action.permit.window.while-exiled.subject");
    let plural = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("it") => {
            cursor.consume("it")?;
            false
        }
        Some("they") => {
            cursor.consume("they")?;
            true
        }
        Some("that") => {
            cursor.consume_phrase(&["that", "card"])?;
            false
        }
        Some("those") => {
            cursor.consume_phrase(&["those", "cards"])?;
            true
        }
        Some("the") => {
            cursor.consume_phrase(&["the", "exiled"])?;
            let plural = peek_word(cursor, 0, "cards");
            cursor.consume(if plural { "cards" } else { "card" })?;
            plural
        }
        _ => {
            return Err(cursor.fail("the permitted cards: it, they, that card or those cards"));
        }
    };
    cursor.enter("card-action.permit.window.while-exiled.verb");
    cursor.consume(if plural { "remain" } else { "remains" })?;
    cursor.consume("exiled")?;
    Ok(CardPermissionWindowNode::WhileInExile)
}

/// A preposed `during your next turn` (CR 500.1): the window opens as that
/// turn begins and closes as it ends.
fn recognize_during_next_turn_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPermissionWindowNode> {
    cursor.enter("card-action.permit.window.during-next-turn");
    cursor.consume_phrase(&["during", "your", "next", "turn"])?;
    Ok(CardPermissionWindowNode::DuringYourNextTurn)
}

/// `until your next end step`.
fn recognize_next_end_step_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPermissionWindowNode> {
    cursor.enter("card-action.permit.window.next-end-step");
    cursor.consume_phrase(&["until", "your", "next", "end", "step"])?;
    Ok(CardPermissionWindowNode::UntilYourNextEndStep)
}

/// `until [the beginning of] your next upkeep`. Pure lookahead.
pub(in crate::oracle::canonical) fn next_upkeep_window_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let offset = if peek_word(cursor, 1, "the") && peek_word(cursor, 2, "beginning") {
        4
    } else {
        1
    };
    peek_word(cursor, 0, "until")
        && peek_word(cursor, offset, "your")
        && peek_word(cursor, offset + 1, "next")
        && peek_word(cursor, offset + 2, "upkeep")
}

/// `until [the beginning of] your next upkeep` (CR 503.1).
pub(in crate::oracle::canonical) fn recognize_next_upkeep_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPermissionWindowNode> {
    cursor.enter("card-action.permit.window.next-upkeep");
    cursor.consume("until")?;
    if peek_word(cursor, 0, "the") {
        cursor.consume_phrase(&["the", "beginning", "of"])?;
    }
    cursor.consume_phrase(&["your", "next", "upkeep"])?;
    Ok(CardPermissionWindowNode::UntilYourNextUpkeep)
}

/// `until you exile another card with this NOUN`: the source noun is a
/// registered object or subtype word, as in `cards exiled with this NOUN`.
fn recognize_source_exile_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardPermissionWindowNode> {
    cursor.enter("card-action.permit.window.source-exiles-another");
    cursor.consume_phrase(&["until", "you", "exile", "another", "card", "with", "this"])?;
    let noun = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a source noun after `with this`"))?
        .to_string();
    cursor.require(
        crate::oracle::characteristic_vocabulary::lookup_object_selector_lexeme(&noun).is_some()
            || crate::oracle::characteristic_vocabulary::lookup_noncreature_subtype(&noun)
                .is_some(),
        "a registered source noun after `with this`",
    )?;
    cursor.consume(&noun)?;
    Ok(CardPermissionWindowNode::UntilSourceExilesAnother)
}

/// Whether a trailing permission window starts at the cursor.
fn permission_window_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "until")
        || (peek_word(cursor, 0, "this") && peek_word(cursor, 1, "turn"))
        || (peek_word(cursor, 0, "for") && peek_word(cursor, 1, "as"))
}

/// The trailing window of a permission: the shared play-window duration, the
/// source-control duration, or a window of this family.
fn recognize_trailing_permission_window(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
) -> MachineResult<(Option<EffectDurationNode>, Option<CardPermissionWindowNode>)> {
    if peek_word(cursor, 0, "for") {
        if peek_word(cursor, 4, "you") && peek_word(cursor, 5, "control") {
            // `for as long as you control this creature|NAME` (CR 611.2b):
            // the shared source reference, with the program's name links.
            return Ok((
                Some(recognize_source_control_duration(
                    cursor,
                    frame.name_links,
                    frame.name_failure,
                )?),
                None,
            ));
        }
        return Ok((None, Some(recognize_exiled_window(cursor)?)));
    }
    if next_upkeep_window_starts(cursor) {
        return Ok((None, Some(recognize_next_upkeep_window(cursor)?)));
    }
    if peek_word(cursor, 0, "until") && peek_word(cursor, 1, "your") && peek_word(cursor, 3, "end")
    {
        return Ok((None, Some(recognize_next_end_step_window(cursor)?)));
    }
    if peek_word(cursor, 0, "until") && peek_word(cursor, 1, "you") {
        return Ok((None, Some(recognize_source_exile_window(cursor)?)));
    }
    Ok((Some(recognize_play_window_duration(cursor)?), None))
}

/// `without paying its|their mana cost(s)`.
fn recognize_without_paying(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<bool> {
    if !peek_word(cursor, 0, "without") {
        return Ok(false);
    }
    cursor.enter("card-action.permit.base-cost");
    cursor.consume_phrase(&["without", "paying"])?;
    let (possessive, noun) = if peek_word(cursor, 0, "their") {
        ("their", "costs")
    } else {
        ("its", "cost")
    };
    cursor.consume_phrase(&[possessive, "mana", noun])?;
    Ok(true)
}

/// `[,] and mana of any type can be spent ...` / `[,] and you may spend
/// [TYPE] mana as though ...`: a spending allowance coordinated with the
/// permission it qualifies (CR 609.4b). Pure lookahead.
fn coordinated_spending_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = usize::from(peek_word(cursor, 0, ","));
    if !peek_word(cursor, offset, "and") {
        return false;
    }
    let mut probe = cursor.clone();
    let you_may = peek_word(cursor, offset + 1, "you") && peek_word(cursor, offset + 2, "may");
    let clause = cursor.position() + offset + 1 + if you_may { 2 } else { 0 };
    probe.advance_to(clause).is_ok() && mana_spend_allowance_starts(&probe)
}

/// The permitted casts restated after `to cast`: `it`, `them`, `that
/// spell`, `those spells`, `spells this way` or `a spell this way`.
fn recognize_permitted_spells_anaphor(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("card-action.permit.spending.spells");
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("it") => cursor.consume("it"),
        Some("them") => cursor.consume("them"),
        Some("that") => cursor.consume_phrase(&["that", "spell"]),
        Some("those") => cursor.consume_phrase(&["those", "spells"]),
        Some("spells") => cursor.consume_phrase(&["spells", "this", "way"]),
        Some("a") => cursor.consume_phrase(&["a", "spell", "this", "way"]),
        _ => Err(cursor.fail(
            "the permitted spells: it, them, that spell, those spells or spells cast this way",
        )),
    }
}

/// `[you may] ALLOWANCE to cast SPELLS`: the active allowance is the
/// player's (`you may spend`), the passive one has no actor (`mana of any
/// type can be spent`). The scope restates the permitted casts; a
/// scope-less allowance is not this permission's.
pub(in crate::oracle::canonical) fn recognize_spending_clause(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaSpendAllowanceNode> {
    cursor.enter("card-action.permit.spending.actor");
    let active = peek_word(cursor, 0, "you");
    if active {
        cursor.consume_phrase(&["you", "may"])?;
    }
    cursor.require(
        active == peek_word(cursor, 0, "spend"),
        "`you may spend ...` or `mana of any type can be spent ...`",
    )?;
    let allowance = recognize_mana_spend_allowance(cursor)?;
    cursor.enter("card-action.permit.spending.scope");
    cursor.consume_phrase(&["to", "cast"])?;
    recognize_permitted_spells_anaphor(cursor)?;
    Ok(allowance)
}

fn recognize_coordinated_spending(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ManaSpendAllowanceNode>> {
    if !coordinated_spending_starts(cursor) {
        return Ok(None);
    }
    cursor.enter("card-action.permit.spending.coordinated");
    if peek_word(cursor, 0, ",") {
        cursor.consume(",")?;
    }
    cursor.consume("and")?;
    recognize_spending_clause(cursor).map(Some)
}

/// `. Mana of any type can be spent to cast spells this way` or `. If you
/// cast a spell this way, ALLOWANCE to cast it`: the same allowance stated
/// by the sentence after the permission. Pure lookahead.
fn spending_sentence_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if cursor.peek() != Some(".") {
        return false;
    }
    let mut probe = cursor.clone();
    let condition = ["if", "you", "cast", "a", "spell", "this", "way", ","]
        .iter()
        .enumerate()
        .all(|(offset, word)| peek_word(cursor, 1 + offset, word));
    let clause = cursor.position() + 1 + if condition { 8 } else { 0 };
    if probe.advance_to(clause).is_err() {
        return false;
    }
    let you_may = peek_word(&probe, 0, "you") && peek_word(&probe, 1, "may");
    if you_may && probe.advance_to(clause + 2).is_err() {
        return false;
    }
    mana_spend_allowance_starts(&probe) && (condition || !you_may)
}

/// The spending sentence after the permission. Its condition (`If you cast
/// a spell this way`) is exactly the use of this permission, so it states
/// the permission's own allowance. The final terminator stays with the
/// enclosing sequence.
fn recognize_spending_sentence(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ManaSpendAllowanceNode> {
    cursor.enter("card-action.permit.spending.sentence");
    cursor.consume(".")?;
    if peek_word(cursor, 0, "if") {
        cursor.enter("card-action.permit.spending.cast-condition");
        cursor.consume_phrase(&["if", "you", "cast", "a", "spell", "this", "way", ","])?;
    }
    let allowance = recognize_spending_clause(cursor)?;
    cursor.enter("card-action.permit.spending.terminator");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the spending sentence",
    )?;
    Ok(allowance)
}

/// Where the permitted cards of a quantified query are.
enum PermittedCardOrigin {
    /// `from among them|those cards|the exiled cards|cards exiled with this`,
    /// `from among [the] [QUALIFIER] cards VERBed this way` and `from among
    /// those QUALIFIER cards`: the bound collection, with the qualifier the
    /// restatement adds to the permitted query (`those nonland cards`).
    Collection {
        from: CardCollectionReferenceNode,
        qualifier: Option<ObjectPredicate>,
        via: Option<CardCollectionVerb>,
    },
    /// `from your|target player's|that player's|each opponent's ZONE [or
    /// ZONE]`: one owner's zones, read as one union (`from your hand or
    /// graveyard`).
    Zone {
        zone: CardZoneName,
        owner: CardZoneOwnerNode,
        additional: Vec<CardZoneName>,
    },
    /// `from the command zone` (CR 408.1): the controller's command zone.
    CommandZone,
}

/// Whether a registered zone noun of a permitted origin stands at `offset`.
fn origin_zone_word_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    ["graveyard", "hand", "exile", "library"]
        .iter()
        .any(|zone| peek_word(cursor, offset, zone))
}

/// `each opponent's` / `an opponent's`: the possessive of the opponents of
/// the ability's controller, before a graveyard.
fn opponent_possessive_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        raw.eq_ignore_ascii_case("opponent's") || raw.eq_ignore_ascii_case("opponent\u{2019}s")
    })
}

/// `[the|those] [QUALIFIER] cards [VERBed this way]` after `from among`: the
/// scope's antecedent collection restated by its producing verb (`cards
/// revealed this way`, `the nonland cards exiled this way`), or a qualified
/// plural anaphor (`those nonland cards`). The qualifier is the shared object
/// noun query and the restatement is the shared `VERBed this way` reader of
/// the selection operand; the result is the same `Antecedent` + `via`
/// selection the lowerer proves. `None` claims nothing (`them`, `those
/// cards`, `the exiled cards` keep the shared collection reference, and an
/// unread tail is left to it).
fn recognize_restated_collection_origin(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<PermittedCardOrigin>> {
    // The shared reference keeps every phrase it reads (`those exiled
    // cards`), unless a `VERBed this way` restatement follows it.
    let mut probe = cursor.clone();
    if matches!(
        try_recognize_card_collection_reference(&mut probe),
        CollectionOperandAttempt::Recognized(_)
    ) && !this_way_verb_starts(&probe)
    {
        return Ok(None);
    }
    let mut trial = cursor.clone();
    trial.enter("card-action.permit.origin.restated");
    let determiner = ["the", "those"]
        .into_iter()
        .find(|word| peek_word(&trial, 0, word));
    if let Some(determiner) = determiner {
        trial.consume(determiner)?;
    }
    let qualifier = if peek_word(&trial, 0, "cards") {
        trial.consume("cards")?;
        None
    } else {
        trial.enter("card-action.permit.origin.restated.qualifier");
        let Ok(query) = recognize_object_noun_query(&mut trial, ObjectQueryContext::ORDINARY)
        else {
            return Ok(None);
        };
        if !query.relations().is_empty() || !query.predicate().is_in_domain(ObjectKind::Card) {
            return Ok(None);
        }
        Some(query.predicate().clone())
            .filter(|predicate| *predicate != ObjectPredicate::ObjectKind(ObjectKind::Card))
    };
    let via = if this_way_verb_starts(&trial) {
        trial.enter("card-action.permit.origin.restated.verb");
        Some(recognize_this_way_verb(&mut trial)?)
    } else {
        None
    };
    if via.is_none() && !(determiner == Some("those") && qualifier.is_some()) {
        return Ok(None);
    }
    *cursor = trial;
    Ok(Some(PermittedCardOrigin::Collection {
        from: CardCollectionReferenceNode::Antecedent,
        qualifier,
        via,
    }))
}

fn recognize_permitted_card_origin(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PermittedCardOrigin> {
    if peek_word(cursor, 0, "among") {
        cursor.enter("card-action.permit.origin.collection");
        cursor.consume("among")?;
        if let Some(origin) = recognize_restated_collection_origin(cursor)? {
            return Ok(origin);
        }
        let reference = match try_recognize_card_collection_reference(cursor) {
            CollectionOperandAttempt::Recognized(fragment) => fragment.node,
            CollectionOperandAttempt::NotClaimed => {
                return Err(cursor.fail("a bound card collection after `from among`"));
            }
            CollectionOperandAttempt::RejectedCandidate(failure)
            | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        };
        cursor.require(
            matches!(
                reference,
                CardCollectionReferenceNode::Antecedent
                    | CardCollectionReferenceNode::Exiled
                    | CardCollectionReferenceNode::Linked
                    | CardCollectionReferenceNode::LinkedOwned
            ),
            "them, those cards, the exiled cards or cards exiled with the source",
        )?;
        return Ok(PermittedCardOrigin::Collection {
            from: reference,
            qualifier: None,
            via: None,
        });
    }
    if peek_word(cursor, 0, "the") && peek_word(cursor, 1, "command") {
        // `from the command zone` (CR 408.1): only the controller's own
        // command zone holds cards they can cast from it.
        cursor.enter("card-action.permit.origin.command-zone");
        cursor.consume_phrase(&["the", "command", "zone"])?;
        return Ok(PermittedCardOrigin::CommandZone);
    }
    let (owner, zone, additional) = recognize_owned_zone_union(cursor)?;
    cursor.enter("card-action.permit.origin.zone-kind");
    cursor.require(
        std::iter::once(&zone).chain(additional.iter()).all(|zone| {
            matches!(
                zone,
                CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile
            )
        }),
        "a hand, graveyard or exile origin of the permitted cards",
    )?;
    cursor.require(
        !matches!(owner, CardZoneOwnerNode::Players(_))
            || (zone == CardZoneName::Graveyard && additional.is_empty()),
        "a population of owners only for the public graveyard (CR 400.2)",
    )?;
    Ok(PermittedCardOrigin::Zone {
        zone,
        owner,
        additional,
    })
}

/// `OWNER ZONE [or ZONE]`: one owner and their zones, as the shared origin
/// readers (a permission's `from`, a random pick's `from`) name them. The
/// caller decides which zones it can read; the owner grammar is shared.
fn recognize_owned_zone_union(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(CardZoneOwnerNode, CardZoneName, Vec<CardZoneName>)> {
    cursor.enter("card-action.permit.origin.zone");
    let owner = if peek_word(cursor, 0, "your") {
        cursor.consume("your")?;
        CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
    } else if (peek_word(cursor, 0, "a") || peek_word(cursor, 0, "any"))
        && peek_word(cursor, 1, "graveyard")
    {
        // `from a|any graveyard`: any player's graveyard, one public zone
        // union.
        let determiner = cursor.peek().unwrap_or("a").to_owned();
        cursor.consume(&determiner)?;
        CardZoneOwnerNode::Players(PlayerSetReferenceNode::EachPlayer)
    } else if (peek_word(cursor, 0, "an") || peek_word(cursor, 0, "each"))
        && opponent_possessive_at(cursor, 1)
        && peek_word(cursor, 2, "graveyard")
    {
        // `from an|each opponent's graveyard`: the union of the opponents'
        // graveyards, from which the cards are chosen.
        let determiner = cursor.peek().unwrap_or("an").to_owned();
        let role = cursor.peek_ahead(1).unwrap_or("opponent's").to_owned();
        cursor.consume(&determiner)?;
        cursor.consume(&role)?;
        CardZoneOwnerNode::Players(PlayerSetReferenceNode::OpponentsOfAbilityController)
    } else if starts_possessive_target_player(cursor) {
        CardZoneOwnerNode::TargetPlayer(recognize_possessive_target_player(cursor)?)
    } else if let Some(player) = try_recognize_bound_possessive_player(cursor)? {
        // `from that player's|defending player's graveyard`: the player the
        // binding environment names; the zone is that player's own.
        CardZoneOwnerNode::Player(LocalPlayerReference::Bound(player))
    } else {
        return Err(cursor.fail(
            "`among` a bound collection, the command zone, `your` zone, or a bound or targeted player's zone",
        ));
    };
    let zone = recognize_card_zone_atom(cursor)?;
    // `from your hand or graveyard`, `from your graveyard and/or hand`: one
    // owner, several of their zones. A connector not followed by a zone
    // noun is the parent's.
    let mut additional = Vec::new();
    while (peek_word(cursor, 0, "or") || peek_word(cursor, 0, "and/or"))
        && origin_zone_word_at(cursor, 1)
    {
        cursor.enter("card-action.permit.origin.zone-union");
        let connector = cursor.peek().unwrap_or("or").to_owned();
        cursor.consume(&connector)?;
        let other = recognize_card_zone_atom(cursor)?;
        cursor.require(
            other != zone && !additional.contains(&other),
            "distinct zones in one origin union",
        )?;
        additional.push(other);
    }
    Ok((owner, zone, additional))
}

/// CR 601.2a: a card becomes a spell with the same characteristics, so a
/// spell query over the cards to cast reads as the same query in the card
/// domain. Only the domain noun changes; every characteristic is kept.
fn spell_query_as_card_query(predicate: &ObjectPredicate) -> ObjectPredicate {
    match predicate {
        ObjectPredicate::ObjectKind(ObjectKind::Spell) => {
            ObjectPredicate::ObjectKind(ObjectKind::Card)
        }
        ObjectPredicate::Not(operand) => {
            ObjectPredicate::Not(Box::new(spell_query_as_card_query(operand)))
        }
        ObjectPredicate::Intersection(operands) => {
            ObjectPredicate::Intersection(operands.iter().map(spell_query_as_card_query).collect())
        }
        ObjectPredicate::Union(operands) => {
            ObjectPredicate::Union(operands.iter().map(spell_query_as_card_query).collect())
        }
        other => other.clone(),
    }
}

/// Intersects one more qualifier into a query predicate.
fn intersect_predicate(predicate: ObjectPredicate, qualifier: ObjectPredicate) -> ObjectPredicate {
    match predicate {
        ObjectPredicate::Intersection(mut operands) => {
            operands.push(qualifier);
            ObjectPredicate::Intersection(operands)
        }
        other => ObjectPredicate::Intersection(vec![other, qualifier]),
    }
}

/// Lexical lookahead for a mana-value comparison this frame owns: `with
/// mana value ...` or a relative `with [equal or] lesser|greater mana
/// value`. Pure lookahead.
fn spell_comparison_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !peek_word(cursor, 0, "with") {
        return false;
    }
    let relative_at = |offset: usize| {
        (peek_word(cursor, offset, "lesser") || peek_word(cursor, offset, "greater"))
            && peek_word(cursor, offset + 1, "mana")
            && peek_word(cursor, offset + 2, "value")
    };
    (peek_word(cursor, 1, "mana") && peek_word(cursor, 2, "value"))
        || relative_at(1)
        || (peek_word(cursor, 1, "equal") && peek_word(cursor, 2, "or") && relative_at(3))
}

/// The position of the first comparison `with` this frame owns before the
/// end of the clause, for a phrase that the shared reader cannot finish
/// with it. Pure lookahead.
fn owned_comparison_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let mut trial = cursor.clone();
    for offset in 0..24 {
        match trial.peek() {
            None | Some("." | ";" | ",") => return None,
            _ => {}
        }
        if spell_comparison_starts(&trial) {
            return Some(offset);
        }
        if peek_word(&trial, 0, "from") {
            return None;
        }
        trial.advance_to(trial.position() + 1).ok()?;
    }
    None
}

/// The antecedent spell a relative comparison (`with equal or lesser mana
/// value`) is measured against: the spell the triggering cast event records
/// (CR 603.2). Any other antecedent stays an explicit failure.
fn antecedent_spell_mana_value(cursor: &OracleTokenCursor<'_>) -> MachineResult<NumericExpression> {
    cursor.require(
        cursor
            .binding_environment()
            .is_some_and(|environment| environment.frame.event_spell),
        "a triggering cast event whose spell the relative mana-value comparison names",
    )?;
    Ok(NumericExpression::EventValue(
        EventNumericBinding::CastSpellManaValue,
    ))
}

/// `lesser|greater mana value`: the implicit right operand of a relative
/// comparison (CR 202.3) is the mana value of the clause's antecedent. The
/// spell a triggering cast event records first (CR 603.2, `Whenever you
/// cast a legendary spell, exile ... a legendary nonland card with lesser
/// mana value`); otherwise the same antecedent `its mana value` names,
/// through the one possessive resolver: the object an earlier instruction
/// of the resolution sacrificed or moved (`you may sacrifice another
/// creature. If you do, reveal ... a nonlegendary creature card with lesser
/// mana value`), a declared target (`Exile target creature you control,
/// then reveal ... a creature card with greater mana value`), or the
/// event's object. The comparative is read as that possessive over a same-
/// length token view; nothing is approximated, and a clause without any
/// antecedent keeps the resolver's explicit failure.
fn relative_comparison_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("card-action.permit.query.comparison.relative-antecedent");
    let comparative = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("lesser") || raw.eq_ignore_ascii_case("greater"))
        .map(str::to_owned)
        .ok_or_else(|| cursor.fail("`lesser` or `greater` mana value"))?;
    if cursor
        .binding_environment()
        .is_some_and(|environment| environment.frame.event_spell)
    {
        cursor.consume(&comparative)?;
        cursor.consume_phrase(&["mana", "value"])?;
        return Ok(NumericExpression::EventValue(
            EventNumericBinding::CastSpellManaValue,
        ));
    }
    let start = cursor.position();
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[start].raw = "its".to_string();
    let environment = super::installed_binding_environment(cursor);
    let mut trial = cursor.with_tokens(&view);
    let expression = super::recognize_environment_possessive_property(&mut trial, &environment)?;
    let end = trial.position();
    cursor.consume(&comparative)?;
    cursor.consume_phrase(&["mana", "value"])?;
    cursor.require(
        cursor.position() == end,
        "the mana value of the relative comparison's antecedent",
    )?;
    Ok(expression)
}

/// The right operand of a mana-value comparison: `that damage` (the amount
/// the triggering damage event records, CR 120.3), `that spell's mana value`
/// (the triggering cast's spell), or the shared query numeric expression
/// (`X`, `the number of Spirits you control`, `this creature's power`). A
/// demonstrative without its event is an explicit failure, never zero.
fn recognize_comparison_operand(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
) -> MachineResult<NumericExpression> {
    if peek_word(cursor, 0, "that") && peek_word(cursor, 1, "damage") {
        cursor.enter("card-action.permit.query.comparison.event-damage");
        cursor.consume_phrase(&["that", "damage"])?;
        cursor.require(
            cursor.event_numeric_binding() == Some(EventNumericBinding::DamageAmount),
            "a triggering damage event whose amount `that damage` names",
        )?;
        return Ok(NumericExpression::EventValue(
            EventNumericBinding::DamageAmount,
        ));
    }
    if peek_word(cursor, 0, "that")
        && cursor.peek_ahead(1).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("spell's") || raw.eq_ignore_ascii_case("spell\u{2019}s")
        })
        && peek_word(cursor, 2, "mana")
    {
        cursor.enter("card-action.permit.query.comparison.event-spell");
        let possessive = cursor.peek_ahead(1).unwrap_or("spell's").to_owned();
        cursor.consume("that")?;
        cursor.consume(&possessive)?;
        cursor.consume_phrase(&["mana", "value"])?;
        return antecedent_spell_mana_value(cursor);
    }
    cursor.enter("card-action.permit.query.comparison.expression");
    // The query grammar first (source properties, `X`); a right operand it
    // does not read (`the number of creatures you control`, `the greatest
    // power among ...`) is the shared comparison right-hand side, the same
    // grammar a selector comparison reads before `from`.
    let mut query = cursor.clone();
    let expression = match recognize_query_numeric_expression(&mut query) {
        Ok(expression) => {
            *cursor = query;
            expression
        }
        Err(first) => {
            let mut comparison = cursor.clone();
            match super::arithmetic_expression::recognize_comparison_rhs_expression(&mut comparison)
            {
                Ok(expression) => {
                    *cursor = comparison;
                    expression
                }
                Err(_) => return Err(first),
            }
        }
    };
    // The source's counters or characteristics are read only where the
    // frame proves its source (CR 608.2h), as in the shared selector.
    cursor.enter("card-action.permit.query.comparison.source-context");
    cursor.require(
        frame.source_available || !numeric_expression_reads_source(&expression),
        "a source whose counters or characteristics the comparison reads",
    )?;
    Ok(expression)
}

/// Whether an expression reads the ability source's counters or
/// characteristics, directly or inside arithmetic.
fn numeric_expression_reads_source(expression: &NumericExpression) -> bool {
    match expression {
        NumericExpression::CountCounters {
            object: LocalObjectReference::SourceSelf,
            ..
        }
        | NumericExpression::ObjectProperty {
            object: LocalObjectReference::SourceSelf,
            ..
        } => true,
        NumericExpression::Add { left, right }
        | NumericExpression::Subtract { left, right }
        | NumericExpression::Multiply { left, right }
        | NumericExpression::Divide { left, right, .. } => {
            numeric_expression_reads_source(left) || numeric_expression_reads_source(right)
        }
        _ => false,
    }
}

/// `with mana value [equal to|less than|greater than [or equal to]] OPERAND
/// [or less|or greater]` and the relative `with [equal or] lesser|greater
/// mana value` (CR 202.3): one mana-value comparison of the permitted cards
/// with a numeric expression or with the antecedent spell's mana value.
/// The parent intersects the comparison into the whole query.
fn recognize_spell_comparison_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("card-action.permit.query.comparison");
    cursor.consume("with")?;
    let comparison = |operator, right| ObjectPredicate::NumericComparison {
        left: SelectorNumericProperty::ManaValue,
        operator,
        right: Box::new(right),
    };
    if !peek_word(cursor, 0, "mana") {
        // `with [equal or] lesser|greater mana value`.
        cursor.enter("card-action.permit.query.comparison.relative");
        let inclusive = peek_word(cursor, 0, "equal");
        if inclusive {
            cursor.consume_phrase(&["equal", "or"])?;
        }
        let lesser = peek_word(cursor, 0, "lesser");
        let operator = match (lesser, inclusive) {
            (true, true) => NumericComparisonOperator::LessThanOrEqual,
            (true, false) => NumericComparisonOperator::LessThan,
            (false, true) => NumericComparisonOperator::GreaterThanOrEqual,
            (false, false) => NumericComparisonOperator::GreaterThan,
        };
        return Ok(comparison(
            operator,
            relative_comparison_antecedent(cursor)?,
        ));
    }
    cursor.consume_phrase(&["mana", "value"])?;
    cursor.enter("card-action.permit.query.comparison.relation");
    let prefix = |less: bool, inclusive: bool| match (less, inclusive) {
        (true, true) => NumericComparisonOperator::LessThanOrEqual,
        (true, false) => NumericComparisonOperator::LessThan,
        (false, true) => NumericComparisonOperator::GreaterThanOrEqual,
        (false, false) => NumericComparisonOperator::GreaterThan,
    };
    let mut operator = if peek_word(cursor, 0, "equal") && peek_word(cursor, 1, "to") {
        cursor.consume_phrase(&["equal", "to"])?;
        Some(NumericComparisonOperator::Equal)
    } else if (peek_word(cursor, 0, "less") || peek_word(cursor, 0, "greater"))
        && peek_word(cursor, 1, "than")
    {
        let less = peek_word(cursor, 0, "less");
        cursor.consume_phrase(&[if less { "less" } else { "greater" }, "than"])?;
        let inclusive = peek_word(cursor, 0, "or")
            && peek_word(cursor, 1, "equal")
            && peek_word(cursor, 2, "to");
        if inclusive {
            cursor.consume_phrase(&["or", "equal", "to"])?;
        }
        Some(prefix(less, inclusive))
    } else {
        None
    };
    let right = recognize_comparison_operand(cursor, frame)?;
    if operator.is_none() {
        // `X or less`, `4 or greater`: the postfix direction of a bare
        // operand; a bare operand alone is an equality.
        operator = Some(
            if peek_word(cursor, 0, "or")
                && (peek_word(cursor, 1, "less") || peek_word(cursor, 1, "greater"))
            {
                cursor.enter("card-action.permit.query.comparison.direction");
                let less = peek_word(cursor, 1, "less");
                cursor.consume_phrase(&["or", if less { "less" } else { "greater" }])?;
                prefix(less, true)
            } else {
                NumericComparisonOperator::Equal
            },
        );
    }
    let operator = cursor.require_value(operator, "a mana-value comparison operator")?;
    Ok(comparison(operator, right))
}

/// `... from your graveyard with mana value 4 or less`: a qualifier placed
/// after the origin still qualifies the whole query. Mana value is this
/// frame's comparison; power and toughness keep the shared selector tail.
fn recognize_postposed_numeric_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: ObjectPredicate,
    frame: CardActionReadContext<'_>,
) -> MachineResult<ObjectPredicate> {
    if spell_comparison_starts(cursor) {
        let comparison = recognize_spell_comparison_qualifier(cursor, frame)?;
        return Ok(intersect_predicate(predicate, comparison));
    }
    let property_follows = peek_word(cursor, 1, "power") || peek_word(cursor, 1, "toughness");
    if !(peek_word(cursor, 0, "with") && property_follows) {
        return Ok(predicate);
    }
    cursor.enter("card-action.permit.query.postposed-qualifier");
    cursor.consume("with")?;
    let property = recognize_selector_numeric_property(cursor)?;
    let comparison = recognize_numeric_property_comparison_tail(cursor, property)?;
    Ok(intersect_predicate(predicate, comparison))
}

/// The permitted card noun phrase in the spell and card domains. The
/// ordinary query is read first; a comparison it cannot admit is read again
/// as a resolution-owned query (CR 608.2c), whose comparisons may read the
/// shared numeric expressions the source context proves. When neither can
/// finish the phrase with a comparison this frame owns (`with equal or
/// lesser mana value`, `with mana value less than or equal to that
/// damage`), the phrase is read up to that `with` and this frame reads the
/// comparison. A permission reads the spell and card domains; the stop
/// query of a reveal-until reads the card domain alone.
fn recognize_permitted_noun_phrase(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
    domains: &'static [ObjectKind],
) -> MachineResult<(ObjectNounPhrase, Option<ObjectPredicate>)> {
    let mut first = None;
    for context in [
        ObjectQueryContext::ORDINARY,
        ObjectQueryContext::resolution(frame.source_available),
    ] {
        let expectation = ObjectNounPhraseExpectation {
            domains,
            context,
            allow_random: false,
        };
        let mut trial = cursor.clone();
        match recognize_object_noun_phrase(&mut trial, expectation) {
            Ok(phrase) => {
                *cursor = trial;
                // A comparison the shared reader left unread right after
                // the noun belongs to the same query.
                let comparison = if spell_comparison_starts(cursor) {
                    Some(recognize_spell_comparison_qualifier(cursor, frame)?)
                } else {
                    None
                };
                return Ok((phrase, comparison));
            }
            Err(failure) => {
                first.get_or_insert(failure);
            }
        }
    }
    let first = cursor.require_value(first, "a permitted card noun phrase")?;
    let Some(offset) = owned_comparison_offset(cursor) else {
        return Err(first);
    };
    let end = cursor.position() + offset;
    let phrase = cursor.bounded(end, |inner| {
        recognize_object_noun_phrase(inner, ObjectNounPhraseExpectation::in_domains(domains))
    })?;
    let comparison = recognize_spell_comparison_qualifier(cursor, frame)?;
    Ok((phrase, Some(comparison)))
}

/// `a|N|up to N|any number of|[bare plural] SPELL-OR-CARD-QUERY from ORIGIN`:
/// the permitted cards of a permission as one shared noun phrase (its
/// quantity and query) and an origin. A spell query (`cast`) is read in the
/// card domain. Targets, references and library positions stay with the
/// shared card operand; the phrase is committed at its `from`. `your
/// commander from the command zone` reads the shared commander predicate.
fn try_recognize_permitted_card_query(
    cursor: &mut OracleTokenCursor<'_>,
    verb: CardPermissionVerb,
    frame: CardActionReadContext<'_>,
) -> CollectionOperandAttempt<CardOperandNode> {
    let mut trial = cursor.clone();
    let mut committed = false;
    let result = (|| -> MachineResult<CardOperandNode> {
        trial.enter("card-action.permit.query");
        if your_commander_starts(&trial) {
            // `your commander from the command zone` (CR 903.3): the
            // commander designation and the controller's ownership.
            let predicate = recognize_your_commander(&mut trial)?;
            committed = true;
            trial.enter("card-action.permit.query.commander-origin");
            trial.consume("from")?;
            let origin = recognize_permitted_card_origin(&mut trial)?;
            trial.require(
                matches!(origin, PermittedCardOrigin::CommandZone),
                "the command zone as the origin of your commander",
            )?;
            return Ok(CardOperandNode::CommandZone { predicate });
        }
        let (phrase, comparison) = recognize_permitted_noun_phrase(
            &mut trial,
            frame,
            &[ObjectKind::Spell, ObjectKind::Card],
        )?;
        let quantity = match phrase.determiner {
            None | Some(ObjectDeterminer::Universal { each: false }) => {
                CardSelectionQuantityNode::All { except_cast: false }
            }
            Some(ObjectDeterminer::Chosen {
                quantity,
                another: false,
            }) => match quantity {
                ChosenObjectQuantity::Exactly(count) => CardSelectionQuantityNode::Exactly(count),
                ChosenObjectQuantity::UpTo(count) => CardSelectionQuantityNode::UpTo(count),
                ChosenObjectQuantity::AnyNumber => CardSelectionQuantityNode::AnyNumber,
            },
            _ => return Err(trial.fail("a selection quantity or a bare plural of permitted cards")),
        };
        // `a card you own from outside the game` (CR 400.11a): the card
        // query of the shared hidden choice, whose source is the acting
        // player's cards outside the game. The permission is committed at
        // its origin.
        if outside_game_origin_starts(&trial) {
            trial.enter("card-action.permit.query.outside-game");
            consume_outside_game_origin(&mut trial)?;
            committed = true;
            trial.require(
                !phrase.exclude_source,
                "a card query without a source exclusion",
            )?;
            let domain = phrase.domain;
            let predicate = match domain {
                Some(ObjectKind::Spell) => {
                    trial.require(
                        verb == CardPermissionVerb::Cast,
                        "`cast` for a permitted spell query",
                    )?;
                    spell_query_as_card_query(phrase.query.predicate())
                }
                Some(ObjectKind::Card) => phrase.query.predicate().clone(),
                _ => return Err(trial.fail("a spell or card query")),
            };
            trial.enter("card-action.permit.query.outside-game.owner");
            outside_game_owned_query(&mut trial, phrase.query)?;
            let predicate = match comparison {
                Some(comparison) => intersect_predicate(predicate, comparison),
                None => predicate,
            };
            trial.require(
                predicate.is_in_domain(ObjectKind::Card),
                "a card-domain query over the permitted cards",
            )?;
            return Ok(CardOperandNode::HiddenChoice(HiddenCardChoiceNode {
                quantity,
                predicate,
                source: HiddenCardSourceNode::OutsideGame,
                random: false,
            }));
        }
        trial.require(
            !phrase.exclude_source && phrase.query.relations().is_empty(),
            "an unscoped spell or card query without a source exclusion",
        )?;
        let predicate = match phrase.domain {
            Some(ObjectKind::Spell) => {
                trial.require(
                    verb == CardPermissionVerb::Cast,
                    "`cast` for a permitted spell query",
                )?;
                spell_query_as_card_query(phrase.query.predicate())
            }
            Some(ObjectKind::Card) => phrase.query.predicate().clone(),
            _ => return Err(trial.fail("a spell or card query")),
        };
        let predicate = match comparison {
            Some(comparison) => intersect_predicate(predicate, comparison),
            None => predicate,
        };
        trial.enter("card-action.permit.query.origin");
        trial.consume("from")?;
        committed = true;
        let origin = recognize_permitted_card_origin(&mut trial)?;
        // `from among those nonland cards`: the restatement's qualifier
        // narrows the same query.
        let predicate = match &origin {
            PermittedCardOrigin::Collection {
                qualifier: Some(qualifier),
                ..
            } => intersect_predicate(predicate, qualifier.clone()),
            _ => predicate,
        };
        let predicate = recognize_postposed_numeric_qualifier(&mut trial, predicate, frame)?;
        trial.enter("card-action.permit.query.domain");
        trial.require(
            predicate.is_in_domain(ObjectKind::Card),
            "a card-domain query over the permitted cards",
        )?;
        let predicate =
            (predicate != ObjectPredicate::ObjectKind(ObjectKind::Card)).then_some(predicate);
        Ok(match origin {
            PermittedCardOrigin::Collection { from, via, .. } => {
                CardOperandNode::Selection(CardSelectionOperandNode {
                    quantity,
                    predicate,
                    from,
                    via,
                    random: false,
                    slots: None,
                })
            }
            PermittedCardOrigin::Zone {
                zone,
                owner,
                additional,
            } => CardOperandNode::ZoneCollection(CardZoneCollectionNode {
                zone,
                owner,
                predicate,
                quantity: match quantity {
                    CardSelectionQuantityNode::All { .. } => None,
                    other => Some(other),
                },
                additional_zones: additional,
                drawn_this_turn: false,
                except_end: None,
            }),
            PermittedCardOrigin::CommandZone => {
                return Err(trial.fail("`your commander` as the card cast from the command zone"));
            }
        })
    })();
    match result {
        Ok(node) => {
            trial.enter("card-action.permit.query.complete");
            let end_position = trial.position();
            *cursor = trial;
            CollectionOperandAttempt::Recognized(RecognizedEffectFragment { node, end_position })
        }
        Err(failure) if committed => CollectionOperandAttempt::FailedCommitted(failure),
        Err(failure) => CollectionOperandAttempt::RejectedCandidate(failure),
    }
}

fn recognize_reveal_until(
    cursor: &mut OracleTokenCursor<'_>,
    verb: CardCollectionVerb,
    frame: CardActionReadContext<'_>,
) -> MachineResult<CardActionNode> {
    cursor.enter("card-action.reveal-until.source");
    cursor.consume_phrase(&["cards", "from", "the", "top", "of"])?;
    if peek_word(cursor, 0, "it") {
        // `Shuffle your library, then reveal cards from the top of it`: the
        // library the same sentence named last (CR 608.2c).
        cursor.enter("card-action.reveal-until.source-anaphor");
        super::require_sentence_library(cursor)?;
        cursor.consume("it")?;
    } else {
        cursor.consume_phrase(&["your", "library"])?;
    }
    cursor.enter("card-action.reveal-until.condition");
    cursor.consume("until")?;
    if let Some(minimum) = super::recognize_exiled_total_stop(cursor, verb)? {
        return Ok(CardActionNode::RevealUntil {
            quantity: minimum,
            predicate: ObjectPredicate::ObjectKind(ObjectKind::Card),
            owner: LocalPlayerReference::Controller,
            verb,
            stop: super::LibraryUntilStop::TotalManaValue,
        });
    }
    // The acting player restated (`until you reveal a land card`, or `they`
    // after a player performer's person shift), or the passive stop
    // condition with the same count and query (`until four land cards are
    // revealed`, `until a creature card is revealed`): one stop condition
    // on the cards the action itself reveals or exiles (CR 701.20a).
    let active = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("they") || raw.eq_ignore_ascii_case("you"));
    if active {
        let actor = cursor.peek().unwrap_or("you").to_ascii_lowercase();
        cursor.consume(&actor)?;
        cursor.consume(match verb {
            CardCollectionVerb::Revealed => "reveal",
            CardCollectionVerb::Exiled => "exile",
            // A mill has a fixed count (CR 701.13a); it never stops on a match.
            CardCollectionVerb::Milled => {
                return Err(cursor.fail("a reveal or exile performed until a match"));
            }
        })?;
    }
    cursor.enter("card-action.reveal-until.quantity");
    // One object noun phrase: its count and card query; this parent
    // type-checks a chosen exact count of unscoped cards. The stop query is
    // the same resolution-owned card query a permission reads (CR 608.2c):
    // a comparison may read the source's numeric facts where the frame
    // proves its source, and a relative `with lesser mana value` reads the
    // clause's antecedent (`relative_comparison_antecedent`).
    // `until you reveal a number of Zombie creature cards equal to AMOUNT`
    // (CR 107.1): the shared deferred quantity, closed after the query.
    let deferred = if active {
        recognize_deferred_quantity(cursor)?
    } else {
        None
    };
    let (phrase, comparison) = recognize_permitted_noun_phrase(cursor, frame, &[ObjectKind::Card])?;
    if !active {
        // `is|are revealed`: the participle of the action's own verb, the
        // auxiliary agreeing with the stated count.
        cursor.enter("card-action.reveal-until.passive");
        let singular = matches!(
            &phrase.determiner,
            Some(ObjectDeterminer::Chosen {
                quantity: ChosenObjectQuantity::Exactly(count),
                ..
            }) if *count == NumericExpression::from(1)
        );
        cursor.consume(if singular { "is" } else { "are" })?;
        cursor.consume(verb.participle())?;
    }
    let quantity = match (deferred, phrase.determiner) {
        (Some(opened), None) if !phrase.exclude_source => opened.close(cursor, None)?,
        (
            None,
            Some(ObjectDeterminer::Chosen {
                quantity: ChosenObjectQuantity::Exactly(quantity),
                another: false,
            }),
        ) if !phrase.exclude_source => quantity,
        _ => return Err(cursor.fail("`a` or a count of revealed cards")),
    };
    if let NumericExpression::Atom(NumericAtom::Integer(value)) = &quantity {
        cursor.require(*value > 0, "a positive reveal-until quantity")?;
    }
    // Exiling stops at the first matching card (one exile-until writer).
    cursor.require(
        verb == CardCollectionVerb::Revealed || quantity == NumericExpression::from(1),
        "one matching card ends an exile-until",
    )?;
    cursor.enter("card-action.reveal-until.predicate");
    cursor.require(
        phrase.query.relations().is_empty() && phrase.domain == Some(ObjectKind::Card),
        "an unscoped card-domain predicate for the revealed cards",
    )?;
    let predicate = match comparison {
        Some(comparison) => intersect_predicate(phrase.query.predicate().clone(), comparison),
        None => phrase.query.predicate().clone(),
    };
    Ok(CardActionNode::RevealUntil {
        quantity,
        predicate,
        owner: LocalPlayerReference::Controller,
        verb,
        stop: super::LibraryUntilStop::Matches,
    })
}

/// `its|the spell's|that spell's mana value`: the mana value of what the
/// frame casts (CR 202.3), the measure of a non-mana alternative cost.
fn recognize_cast_spell_mana_value(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("card-action.permit.alternative-cost.mana-value");
    if peek_word(cursor, 0, "its") {
        cursor.consume("its")?;
    } else {
        let determiner = if peek_word(cursor, 0, "that") {
            "that"
        } else {
            "the"
        };
        cursor.consume(determiner)?;
        let possessive = cursor
            .peek()
            .filter(|raw| {
                raw.eq_ignore_ascii_case("spell's") || raw.eq_ignore_ascii_case("spell\u{2019}s")
            })
            .map(str::to_owned)
            .ok_or_else(|| cursor.fail("`its`, `the spell's` or `that spell's` mana value"))?;
        cursor.consume(&possessive)?;
    }
    cursor.consume_phrase(&["mana", "value"])
}

/// The cost an alternative base cost pays instead of the mana cost: a mana
/// cost (the shared reader), `life equal to MANA-VALUE`, `an amount of {E}
/// equal to MANA-VALUE` (CR 107.14) or `discarding N card(s)`.
fn recognize_alternative_cost_payment(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardCastCostNode> {
    if peek_word(cursor, 0, "by") && peek_word(cursor, 1, "discarding") {
        cursor.enter("card-action.permit.alternative-cost.discard");
        cursor.consume_phrase(&["by", "discarding"])?;
        let count = if peek_word(cursor, 0, "a") {
            cursor.consume("a")?;
            NumericExpression::from(1)
        } else {
            recognize_numeric_expression(cursor, None)?
        };
        let singular = count == NumericExpression::from(1);
        cursor.consume(if singular { "card" } else { "cards" })?;
        return Ok(CardCastCostNode::AlternativeNonMana(
            NonManaCastCostNode::Discard(count),
        ));
    }
    cursor.enter("card-action.permit.alternative-cost");
    cursor.consume_phrase(&["by", "paying"])?;
    if peek_word(cursor, 0, "life") {
        cursor.enter("card-action.permit.alternative-cost.life");
        cursor.consume_phrase(&["life", "equal", "to"])?;
        recognize_cast_spell_mana_value(cursor)?;
        return Ok(CardCastCostNode::AlternativeNonMana(
            NonManaCastCostNode::LifeEqualToManaValue,
        ));
    }
    if peek_word(cursor, 0, "an") && peek_word(cursor, 1, "amount") {
        cursor.enter("card-action.permit.alternative-cost.counters");
        cursor.consume_phrase(&["an", "amount", "of"])?;
        let symbol = cursor.consume_type("counterSymbol")?;
        cursor.require(
            symbol.raw.eq_ignore_ascii_case("{E}"),
            "the registered energy-counter symbol `{E}`",
        )?;
        cursor.consume_phrase(&["equal", "to"])?;
        recognize_cast_spell_mana_value(cursor)?;
        let counter = crate::oracle::counter_name::CounterName::from_parts(["energy"])
            .expect("a non-empty counter name");
        return Ok(CardCastCostNode::AlternativeNonMana(
            NonManaCastCostNode::PlayerCountersEqualToManaValue(counter),
        ));
    }
    Ok(CardCastCostNode::Alternative(recognize_mana_cost(cursor)?))
}

/// `by paying COST | by discarding N cards rather than paying its|their mana
/// cost(s)` (CR 118.9): the substituted cost, then the replaced mana cost.
fn recognize_alternative_base_cost(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardCastCostNode>> {
    if !(peek_word(cursor, 0, "by")
        && (peek_word(cursor, 1, "paying") || peek_word(cursor, 1, "discarding")))
    {
        return Ok(None);
    }
    let cost = recognize_alternative_cost_payment(cursor)?;
    cursor.enter("card-action.permit.alternative-cost.replaced");
    cursor.consume_phrase(&["rather", "than", "paying"])?;
    let (possessive, noun) = if peek_word(cursor, 0, "their") {
        ("their", "costs")
    } else {
        ("its", "cost")
    };
    cursor.consume_phrase(&[possessive, "mana", noun])?;
    Ok(Some(cost))
}

/// The base-cost policy of the frame, where Oracle states it.
fn recognize_cast_cost_policy(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardCastCostNode> {
    if recognize_without_paying(cursor)? {
        return Ok(CardCastCostNode::WithoutManaCost);
    }
    Ok(recognize_alternative_base_cost(cursor)?.unwrap_or(CardCastCostNode::Printed))
}

/// `if able` after an imperative cast (CR 608.2g): the player must cast
/// the cards when a legal cast exists. Consumed only when complete.
fn recognize_if_able(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<bool> {
    if !(peek_word(cursor, 0, "if") && peek_word(cursor, 1, "able")) {
        return Ok(false);
    }
    cursor.enter("card-action.cast.if-able");
    cursor.consume_phrase(&["if", "able"])?;
    Ok(true)
}

/// The end of a frame without a stated window: the sentence end, a
/// spending-policy coordinator, or a postposed `if CONDITION` that the
/// enclosing sequence owns (CR 608.2c).
fn permission_ends_without_window(cursor: &OracleTokenCursor<'_>) -> bool {
    matches!(cursor.peek(), None | Some("."))
        || coordinated_spending_starts(cursor)
        || peek_word(cursor, 0, "if")
        // `, where X is EXPR` (CR 107.3): the sentence owns the definition.
        || where_x_definition_starts(cursor)
}

/// Lexical lookahead for the graveyard-exile sentence that amends the
/// spells this frame casts: `. If ... would be put into ...`.
fn cast_graveyard_exile_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, ".")
        && peek_word(cursor, 1, "if")
        && (2..12).any(|offset| {
            peek_word(cursor, offset, "would")
                && peek_word(cursor, offset + 1, "be")
                && peek_word(cursor, offset + 2, "put")
                && peek_word(cursor, offset + 3, "into")
        })
}

/// `. If SPELLS would be put into GRAVEYARD, exile it|them instead`: the
/// replacement the cast spells carry (CR 614.1a). SPELLS restates them:
/// `that spell`, `those spells`, or `a [PREDICATE] spell cast this way`,
/// whose predicate is read by the shared noun phrase in the spell domain
/// and checked on the card (CR 601.2a: same characteristics). The final
/// sentence terminator stays with the enclosing sequence.
fn recognize_cast_graveyard_exile(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CastGraveyardExileNode> {
    cursor.enter("card-action.cast.graveyard-exile");
    cursor.consume(".")?;
    cursor.consume("if")?;
    cursor.enter("card-action.cast.graveyard-exile.spells");
    let (predicate, plural) = if peek_word(cursor, 0, "that") {
        cursor.consume_phrase(&["that", "spell"])?;
        (None, false)
    } else if peek_word(cursor, 0, "those") {
        cursor.consume_phrase(&["those", "spells"])?;
        (None, true)
    } else {
        // `a|an [PREDICATE] spell cast this way`: the noun phrase is read on
        // a bounded view that ends before its `cast this way` participle.
        let length = (1..10)
            .find(|offset| {
                peek_word(cursor, *offset, "cast")
                    && peek_word(cursor, offset + 1, "this")
                    && peek_word(cursor, offset + 2, "way")
            })
            .ok_or_else(|| {
                cursor.fail("`that spell`, `those spells` or `a spell cast this way`")
            })?;
        let end = cursor.position() + length;
        let phrase = cursor.bounded(end, |inner| {
            recognize_object_noun_phrase(
                inner,
                ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Spell]),
            )
        })?;
        cursor.require(
            matches!(
                phrase.determiner,
                Some(ObjectDeterminer::Chosen {
                    quantity: ChosenObjectQuantity::Exactly(_),
                    another: false,
                })
            ) && !phrase.exclude_source
                && phrase.query.relations().is_empty()
                && phrase.domain == Some(ObjectKind::Spell),
            "an unscoped spell query restating the spells cast this way",
        )?;
        let predicate = spell_query_as_card_query(phrase.query.predicate());
        cursor.consume_phrase(&["cast", "this", "way"])?;
        (
            (predicate != ObjectPredicate::ObjectKind(ObjectKind::Card)).then_some(predicate),
            false,
        )
    };
    cursor.enter("card-action.cast.graveyard-exile.event");
    cursor.consume_phrase(&["would", "be", "put", "into"])?;
    let graveyard = if peek_word(cursor, 0, "your") {
        cursor.consume("your")?;
        CastGraveyardOwnerNode::Controller
    } else if peek_word(cursor, 0, "a") || peek_word(cursor, 0, "their") {
        let word = cursor.peek().unwrap_or("a").to_string();
        cursor.consume(&word)?;
        CastGraveyardOwnerNode::Any
    } else {
        cursor.consume_phrase(&["its", "owner's"])?;
        CastGraveyardOwnerNode::Any
    };
    cursor.consume("graveyard")?;
    cursor.enter("card-action.cast.graveyard-exile.replacement");
    cursor.consume_phrase(&[",", "exile"])?;
    // A plural restatement takes `them`; `a spell cast this way` / `that
    // spell` takes `it`.
    let pronoun = if plural || peek_word(cursor, 0, "them") {
        "them"
    } else {
        "it"
    };
    cursor.require(
        plural == (pronoun == "them"),
        "a pronoun agreeing with the restated spells",
    )?;
    cursor.consume(pronoun)?;
    cursor.consume("instead")?;
    cursor.enter("card-action.cast.graveyard-exile.terminator");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the replacement sentence",
    )?;
    Ok(CastGraveyardExileNode {
        predicate,
        graveyard,
    })
}

/// `cast SOURCE from ZONE`: the cast object is the ability's own card, read
/// whole by the shared source reference and followed by its written zone.
/// Pure lookahead.
fn permitted_source_card_starts(
    cursor: &OracleTokenCursor<'_>,
    verb: CardPermissionVerb,
    frame: CardActionReadContext<'_>,
) -> bool {
    let mut probe = cursor.clone();
    verb == CardPermissionVerb::Cast
        && recognize_source_reference(&mut probe, frame.name_links, frame.name_failure).is_ok()
        && peek_word(&probe, 0, "from")
}

fn recognize_card_permission(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
    preposed_window: Option<CardPermissionWindowNode>,
) -> MachineResult<CardPermissionNode> {
    recognize_card_permission_frame(cursor, frame, preposed_window, &mut false)
}

/// Whether the cast frame's own tail starts after its cards: a base-cost
/// policy, a window, a spending policy or the graveyard exile sentence.
/// Pure lookahead; it is the frame's commit point when its cards were read
/// by a shared operand that another frame could also have read.
fn permission_tail_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    peek_word(cursor, 0, "without")
        || (peek_word(cursor, 0, "by")
            && (peek_word(cursor, 1, "paying") || peek_word(cursor, 1, "discarding")))
        || permission_window_starts(cursor)
        || coordinated_spending_starts(cursor)
        || spending_sentence_starts(cursor)
        || cast_graveyard_exile_starts(cursor)
        || cast_cost_increase_starts(cursor)
}

/// Lexical lookahead for the sentence that increases the cost of the spells
/// this frame casts: `. A|Each spell cast [by an opponent] this way costs`.
fn cast_cost_increase_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !(peek_word(cursor, 0, ".")
        && (peek_word(cursor, 1, "a") || peek_word(cursor, 1, "each"))
        && peek_word(cursor, 2, "spell")
        && peek_word(cursor, 3, "cast"))
    {
        return false;
    }
    // `by an opponent` is three words between `cast` and `this way`.
    let way = if peek_word(cursor, 4, "by") { 7 } else { 4 };
    peek_word(cursor, way, "this") && peek_word(cursor, way + 1, "way")
}

/// `. A|Each spell cast [by an opponent] this way costs MANA more to cast`:
/// the subject restates exactly the spells this frame casts, so the increase
/// belongs to its cast record (CR 601.2f). A reduction, a variable amount or
/// another caster is not this sentence. The final terminator stays with the
/// enclosing sequence.
fn recognize_cast_cost_increase(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CastCostIncreaseNode> {
    cursor.enter("card-action.cast.cost-increase");
    cursor.consume(".")?;
    let determiner = if peek_word(cursor, 0, "each") {
        "each"
    } else {
        "a"
    };
    cursor.consume_phrase(&[determiner, "spell", "cast"])?;
    cursor.enter("card-action.cast.cost-increase.caster");
    let opponents_only = peek_word(cursor, 0, "by");
    if opponents_only {
        cursor.consume_phrase(&["by", "an", "opponent"])?;
    }
    cursor.consume_phrase(&["this", "way", "costs"])?;
    cursor.enter("card-action.cast.cost-increase.amount");
    let (increase, direction) = recognize_cost_delta(cursor)?;
    cursor.enter("card-action.cast.cost-increase.direction");
    cursor.require(
        direction == CostAdjustmentDirection::More,
        "an increase (`more`) of the spell's cost",
    )?;
    cursor.require(
        !increase.contains_variable_x(),
        "a fixed added mana cost without {X}",
    )?;
    cursor.consume_phrase(&["to", "cast"])?;
    cursor.enter("card-action.cast.cost-increase.terminator");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the cost increase sentence",
    )?;
    Ok(CastCostIncreaseNode {
        increase,
        opponents_only,
    })
}

/// The cast/play frame with its commit point reported: `committed` is set
/// once the frame proved it owns the clause (the permitted query read its
/// `from`, or a tail only this frame reads follows its cards). A failure
/// before that point leaves the clause to other frames.
fn recognize_card_permission_frame(
    cursor: &mut OracleTokenCursor<'_>,
    frame: CardActionReadContext<'_>,
    preposed_window: Option<CardPermissionWindowNode>,
    committed: &mut bool,
) -> MachineResult<CardPermissionNode> {
    let supplied_duration = frame.preposed_duration;
    cursor.enter("card-action.permit.head");
    // `its owner may`: only after a preposed window, whose subject the
    // permitted card restates (`For as long as that card remains exiled,
    // its owner may play it`).
    let grantee = if preposed_window.is_some() && owner_permission_head_starts(cursor) {
        cursor.enter("card-action.permit.grantee.owner");
        cursor.consume_phrase(&["its", "owner"])?;
        CardPermissionGranteeNode::CardOwner
    } else {
        CardPermissionGranteeNode::Controller
    };
    let optional = grantee == CardPermissionGranteeNode::CardOwner || peek_word(cursor, 0, "you");
    if grantee == CardPermissionGranteeNode::CardOwner {
        cursor.consume("may")?;
    } else if optional {
        cursor.consume_phrase(&["you", "may"])?;
    }
    // `you may look at and play|cast CARDS` / `you may look at CARDS`: the
    // look permission coordinated with the play permission, or alone.
    let mut look = false;
    let verb = if optional && look_permission_head_at(cursor, 0) {
        cursor.enter("card-action.permit.look");
        cursor.consume_phrase(&["look", "at"])?;
        if peek_word(cursor, 0, "and") {
            cursor.consume("and")?;
            look = true;
            if peek_word(cursor, 0, "play") {
                cursor.consume("play")?;
                CardPermissionVerb::Play
            } else {
                cursor.consume("cast")?;
                CardPermissionVerb::Cast
            }
        } else {
            CardPermissionVerb::Look
        }
    } else if optional
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("play"))
    {
        cursor.consume("play")?;
        CardPermissionVerb::Play
    } else {
        cursor.consume("cast")?;
        CardPermissionVerb::Cast
    };
    cursor.enter("card-action.permit.cards");
    // `play lands and cast spells from ORIGIN` (CR 305.1, 601.2): a land is
    // played and any other card cast, which is the play verb over every
    // card of the origin; the coordinated nouns name no narrower query.
    // Only a bound collection (`from among them`) is claimed: a whole zone
    // (`from your graveyard`) is the continuous play permission the
    // temporary-rules frame reads (CR 601.3, 611.2).
    let lands_and_spells = verb == CardPermissionVerb::Play
        && ["lands", "and", "cast", "spells", "from", "among"]
            .iter()
            .enumerate()
            .all(|(offset, word)| peek_word(cursor, offset, word));
    let attempt = if lands_and_spells {
        cursor.enter("card-action.permit.lands-and-spells");
        cursor.consume_phrase(&["lands", "and", "cast", "spells", "from"])?;
        *committed = true;
        let cards = match recognize_permitted_card_origin(cursor)? {
            PermittedCardOrigin::Collection {
                from,
                qualifier,
                via,
            } => CardOperandNode::Selection(CardSelectionOperandNode {
                quantity: CardSelectionQuantityNode::All { except_cast: false },
                predicate: qualifier,
                from,
                via,
                random: false,
                slots: None,
            }),
            PermittedCardOrigin::Zone {
                zone,
                owner,
                additional,
            } => CardOperandNode::ZoneCollection(CardZoneCollectionNode {
                zone,
                owner,
                predicate: None,
                quantity: None,
                additional_zones: additional,
                drawn_this_turn: false,
                except_end: None,
            }),
            PermittedCardOrigin::CommandZone => {
                return Err(cursor.fail("lands and spells from a hand, graveyard or exile"));
            }
        };
        CollectionOperandAttempt::Recognized(RecognizedEffectFragment {
            node: cards,
            end_position: cursor.position(),
        })
    } else {
        try_recognize_permitted_card_query(cursor, verb, frame)
    };
    let cards = match attempt {
        CollectionOperandAttempt::Recognized(fragment) => {
            *committed = true;
            fragment.node
        }
        CollectionOperandAttempt::FailedCommitted(failure) => {
            *committed = true;
            return Err(failure);
        }
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_)
            if permitted_source_card_starts(cursor, verb, frame) =>
        {
            // `cast this card|this creature|NAME from ZONE` (CR 601.2a): the
            // source's own card, read by the shared source reference.
            cursor.enter("card-action.permit.cards.source");
            recognize_source_reference(cursor, frame.name_links, frame.name_failure)?;
            *committed = true;
            CardOperandNode::ObjectAntecedent {
                reference: CardCollectionReferenceNode::Selected,
                object: PermanentEffectReference::Source(LocalObjectReference::SourceSelf),
            }
        }
        CollectionOperandAttempt::NotClaimed | CollectionOperandAttempt::RejectedCandidate(_) => {
            let cards = operand(cursor)?;
            *committed |= permission_tail_starts(cursor);
            cards
        }
    };
    // `cast it from your graveyard`: the bound card's zone, restated by the
    // shared permitted-origin reader; only the controller's own zone of one
    // kind restates where a bound card is.
    let origin = if peek_word(cursor, 0, "from")
        && matches!(
            cards,
            CardOperandNode::Reference(CardCollectionReferenceNode::Selected)
                | CardOperandNode::ObjectAntecedent {
                    reference: CardCollectionReferenceNode::Selected,
                    ..
                }
        ) {
        cursor.enter("card-action.permit.cards.origin");
        cursor.consume("from")?;
        *committed = true;
        match recognize_permitted_card_origin(cursor)? {
            PermittedCardOrigin::Zone {
                zone,
                owner: CardZoneOwnerNode::Player(LocalPlayerReference::Controller),
                additional,
            } if additional.is_empty() => Some(zone),
            _ => {
                return Err(
                    cursor.fail("`from your hand|graveyard` restating where the bound card is")
                );
            }
        }
    } else {
        None
    };
    cursor.enter("card-action.permit.object");
    cursor.require(
        matches!(
            cards,
            CardOperandNode::Reference(_)
                | CardOperandNode::ObjectAntecedent { .. }
                | CardOperandNode::Selection(_)
                | CardOperandNode::ZoneCollection(_)
                | CardOperandNode::Targets(_)
                | CardOperandNode::CardCopies { .. }
                | CardOperandNode::CommandZone { .. }
                | CardOperandNode::HiddenChoice(_)
        ),
        "a bound card collection, declared card targets, card copies, your commander or a quantified card query as the cast object",
    )?;
    let mut if_able = recognize_if_able(cursor)?;
    let mut cost = recognize_cast_cost_policy(cursor)?;
    cursor.enter("card-action.permit.window");
    let (duration, window) = if supplied_duration.is_some() || preposed_window.is_some() {
        cursor.require(
            !permission_window_starts(cursor),
            "no second duration after a sentence-level preposed duration",
        )?;
        (supplied_duration.cloned(), preposed_window)
    } else if permission_window_starts(cursor) {
        recognize_trailing_permission_window(cursor, frame)?
    } else if permission_ends_without_window(cursor) {
        (None, None)
    } else {
        (Some(recognize_play_window_duration(cursor)?), None)
    };
    if cost == CardCastCostNode::Printed {
        // `this turn without paying their mana costs`: the base-cost policy
        // may follow the window.
        cost = recognize_cast_cost_policy(cursor)?;
    }
    if !if_able {
        if_able = recognize_if_able(cursor)?;
    }
    cursor.enter("card-action.permit.spending");
    let mut spending = recognize_coordinated_spending(cursor)?;
    let spell_limit = if resulting_spell_limit_starts(cursor) {
        Some(recognize_resulting_spell_limit(cursor)?)
    } else if two_spells_limit_starts(cursor) {
        Some(recognize_two_spells_limit(cursor)?)
    } else if resulting_spell_class_starts(cursor, duration.is_some() || window.is_some()) {
        Some(recognize_resulting_spell_class(cursor, frame)?)
    } else {
        None
    };
    cursor.enter("card-action.cast.optionality");
    cursor.require(
        optional || (duration.is_none() && window.is_none()),
        "an imperative cast performed while the effect resolves, without a window",
    )?;
    cursor.require(
        !(optional && if_able),
        "`if able` only after an imperative cast",
    )?;
    // The sentences that amend the spells this frame casts, each once, in
    // either order: their graveyard exile and their spending allowance.
    let mut graveyard_exile = None;
    let mut cost_increase = None;
    loop {
        if graveyard_exile.is_none() && cast_graveyard_exile_starts(cursor) {
            graveyard_exile = Some(recognize_cast_graveyard_exile(cursor)?);
        } else if cost_increase.is_none() && cast_cost_increase_starts(cursor) {
            cost_increase = Some(recognize_cast_cost_increase(cursor)?);
        } else if spending.is_none() && spending_sentence_starts(cursor) {
            spending = Some(recognize_spending_sentence(cursor)?);
        } else {
            break;
        }
    }
    if verb == CardPermissionVerb::Look {
        // A look grants knowledge for a stated window; it plays nothing, so
        // it has no base cost, spending policy or graveyard replacement.
        cursor.enter("card-action.permit.look.window");
        cursor.require(
            (duration.is_some() || window.is_some())
                && cost == CardCastCostNode::Printed
                && spending.is_none()
                && !if_able
                && graveyard_exile.is_none()
                && cost_increase.is_none()
                && origin.is_none(),
            "a look at bound cards for a stated window (`for as long as they remain exiled`, `this turn`)",
        )?;
    }
    if grantee == CardPermissionGranteeNode::CardOwner {
        // `its owner` and the permitted `it|that card` name one card.
        cursor.enter("card-action.permit.grantee.card");
        cursor.require(
            matches!(
                &cards,
                CardOperandNode::Reference(CardCollectionReferenceNode::Selected)
                    | CardOperandNode::ObjectAntecedent {
                        reference: CardCollectionReferenceNode::Selected,
                        ..
                    }
            ),
            "`it` or `that card`, the one card whose owner the permission names",
        )?;
    }
    Ok(CardPermissionNode {
        verb,
        grantee,
        cards,
        origin,
        duration,
        window,
        optional,
        look,
        cost,
        spending,
        graveyard_exile,
        cost_increase,
        spell_limit,
    })
}

pub(in crate::oracle::canonical) fn recognize_card_action_destination(
    cursor: &mut OracleTokenCursor<'_>,
    verb: &str,
) -> MachineResult<CardMoveDestinationNode> {
    if is_verb_form(&verb, VerbLemma::Exile, VerbForm::Base) {
        // `exile OBJECT face down`: the shared entry-modifier list of the
        // exile destination (CR 406.3).
        let mut modifiers = EntryModifiers::new(CardMoveOwnerNode::EachCardOwner);
        recognize_entry_modifiers(cursor, CardZoneName::Exile, &mut modifiers)?;
        return Ok(CardMoveDestinationNode {
            zone: CardZoneName::Exile,
            owner: CardMoveOwnerNode::EachCardOwner,
            position: None,
            order: None,
            tapped: false,
            entering_counters: modifiers.entering_counters,
            face_down: modifiers.face_down,
            transformed: false,
            shuffle: false,
            attached_to: None,
            origin_library: false,
            attacking: None,
            origin: modifiers.origin,
            until: None,
            alternatives: Vec::new(),
        });
    }
    cursor.enter("card-action.move.destination");
    match try_recognize_card_move_destination(cursor) {
        CardMoveDestinationAttempt::Recognized(fragment) => Ok(fragment.node),
        CardMoveDestinationAttempt::RejectedCandidate(failure)
        | CardMoveDestinationAttempt::FailedCommitted(failure) => return Err(failure),
        CardMoveDestinationAttempt::NotClaimed => {
            return Err(cursor.fail("a typed card destination"));
        }
    }
}

/// Permission owns one complete sentence, including all its coordinated actions.
/// The bounded cursor borrows original tokens and spans; it never retokenizes.
pub(in crate::oracle::canonical) fn recognize_optional_sequence(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<EffectSequenceNode> {
    cursor.enter("program.optional.sentence");
    cursor.consume_phrase(&["you", "may"])?;
    let start = cursor.position();
    let mut end = start;
    let mut parentheses = 0usize;
    let mut quoted = false;
    loop {
        match cursor.peek_ahead(end - start) {
            Some("\"") => quoted = !quoted,
            Some("(") if !quoted => parentheses += 1,
            Some(")") if !quoted => parentheses = parentheses.saturating_sub(1),
            Some(".") if !quoted && parentheses == 0 => break,
            None => return Err(cursor.fail("a complete optional sentence")),
            _ => {}
        }
        end += 1;
    }
    let mut body_cursor =
        OracleTokenCursor::new("optional-sentence-body", cursor.token_slice(start, end + 1));
    // The body cursor counts its tokens from the sentence start: name links
    // and an unresolved name move into that window with it, so the source's
    // own name inside the body (`you may ... equal to NAME's power`) stays
    // linked to the source.
    let body_links = name_links
        .iter()
        .filter_map(|link| super::rebase_name_link(link, start, end + 1))
        .collect::<Vec<_>>();
    let body_failure =
        name_failure.and_then(|failure| super::rebase_name_failure(failure, start, end + 1));
    // The window omits the ability's earlier sentences: a `defending
    // player` written there stays the antecedent `that player` restates.
    let mut body_context = context.clone();
    if let Some(first) = cursor.peek_token() {
        body_context.frame.defending_player_written |=
            super::defending_player_written_before(cursor, first.index);
    }
    let body = recognize_effect_sequence_with_context(
        &mut body_cursor,
        &body_links,
        body_failure.as_ref(),
        &body_context,
    )?;
    cursor.advance_to(end)?;
    Ok(body)
}

/// Whether one of `effects` produces an observed card collection: a look, a
/// reveal (of a library's top cards, of a hand, until a match), a choice of
/// cards, a library top moved, or a mill. Later card references of the same
/// program read that collection (CR 608.2c).
pub(in crate::oracle::canonical) fn effects_observe_cards(effects: &[LocalEffectNode]) -> bool {
    effects.iter().any(|effect| match effect {
        // A look at a face-down permanent observes no card (CR 708.5).
        LocalEffectNode::CardAction(CardActionNode::LookAt(CardOperandNode::PermanentTargets(
            _,
        ))) => false,
        LocalEffectNode::CardAction(CardActionNode::LookAt(_)) => true,
        LocalEffectNode::CardAction(action) => matches!(
            action,
            CardActionNode::Look { .. }
                | CardActionNode::Reveal(_)
                | CardActionNode::RevealUntil { .. }
                | CardActionNode::ChooseFromZone(_)
                | CardActionNode::ChooseHidden(_)
                | CardActionNode::ChooseTargetCards(_)
                | CardActionNode::Move {
                    cards: CardOperandNode::LibraryTop(_),
                    ..
                }
        ),
        LocalEffectNode::MillCards(_) => true,
        LocalEffectNode::PlayerAction(action) => {
            matches!(action.action, SingularPlayerAction::Mill(_))
        }
        LocalEffectNode::OptionalSequence(body) => effects_observe_cards(&body.effects),
        _ => false,
    })
}

/// A card reference that only an observation of this program answers: no
/// linked exile (CR 607.2a) and no typed object, which stay readable from an
/// independent program step.
fn observed_reference(reference: CardCollectionReferenceNode) -> bool {
    matches!(
        reference,
        CardCollectionReferenceNode::Antecedent
            | CardCollectionReferenceNode::Remainder
            | CardCollectionReferenceNode::Other
            | CardCollectionReferenceNode::Selected
            | CardCollectionReferenceNode::Zone
            | CardCollectionReferenceNode::Revealed
    )
}

fn operand_reads_observed_cards(operand: &CardOperandNode) -> bool {
    match operand {
        CardOperandNode::Reference(reference) => observed_reference(*reference),
        CardOperandNode::Selection(selection) => observed_reference(selection.from),
        CardOperandNode::RestatedAntecedent { .. } => true,
        CardOperandNode::ObjectAntecedent { .. }
        | CardOperandNode::ZoneCollection(_)
        | CardOperandNode::Targets(_)
        | CardOperandNode::TargetList(_)
        | CardOperandNode::LibraryTop(_)
        | CardOperandNode::GraveyardPosition(_)
        | CardOperandNode::PermanentTargets(_)
        | CardOperandNode::CardCopies { .. }
        | CardOperandNode::HiddenChoice(_)
        | CardOperandNode::CommandZone { .. } => false,
    }
}

/// Whether every action of `effects` acts only on cards an earlier
/// observation of the program bound: moving, revealing, choosing among or
/// permitting the play of them, possibly under the reader's own `you may`.
/// Such actions do nothing when no observation happened.
pub(in crate::oracle::canonical) fn effects_read_only_observed_cards(
    effects: &[LocalEffectNode],
) -> bool {
    !effects.is_empty()
        && effects.iter().all(|effect| match effect {
            LocalEffectNode::CardAction(action) => match action {
                CardActionNode::Move { cards, .. }
                | CardActionNode::Reveal(cards)
                | CardActionNode::Permit(CardPermissionNode { cards, .. }) => {
                    operand_reads_observed_cards(cards)
                }
                CardActionNode::Choose(selection) => observed_reference(selection.from),
                CardActionNode::PayOrPlaceEach(node) => observed_reference(node.cards),
                CardActionNode::Look { .. }
                | CardActionNode::LookAt(_)
                | CardActionNode::RevealUntil { .. }
                | CardActionNode::Copy { .. }
                | CardActionNode::ChooseFromZone(_)
                | CardActionNode::ChooseHidden(_)
                | CardActionNode::ChooseTargetCards(_)
                | CardActionNode::GrantKeyword(_)
                | CardActionNode::SuspendEventSpell { .. }
                | CardActionNode::PerpetualChange(_)
                | CardActionNode::Shuffle { .. } => false,
            },
            LocalEffectNode::OptionalSequence(body) => {
                effects_read_only_observed_cards(&body.effects)
            }
            _ => false,
        })
}

/// Whether a split program separates an observation from the outcome
/// producer that reads it: a step whose sequence observes cards (a mill, a
/// look, a reveal) followed by an instruction outcome whose producing
/// sentence acts only on those cards and names them explicitly (`Mill three
/// cards. You may put a land card from among them into your hand. If you
/// don't, ...`). Each program step lowers its own card-collection scope, so
/// the producer would read no observation; the caller reads the leading
/// sentences and the producer as one sequence instead (CR 608.2c).
pub(in crate::oracle::canonical) fn program_steps_detach_observed_cards(
    program: &EffectProgramNode,
) -> bool {
    program.steps().windows(2).any(|pair| {
        let EffectProgramNode::Sequence(leading) = &pair[0] else {
            return false;
        };
        let EffectProgramNode::Outcome {
            producer: OutcomeProducer::Action(producer),
            ..
        } = &pair[1]
        else {
            return false;
        };
        let EffectProgramNode::Sequence(action) = producer.as_ref() else {
            return false;
        };
        effects_observe_cards(&leading.effects)
            && effects_read_only_observed_cards(&action.effects)
            && effects_name_observation_explicitly(&action.effects)
    })
}

/// The ends (exclusive, absolute) of the top-level sentences after `from`,
/// up to `end`, each extended over a directly following reminder.
fn following_sentence_ends(cursor: &OracleTokenCursor<'_>, from: usize, end: usize) -> Vec<usize> {
    let tokens = cursor.token_slice(from, end);
    let mut ends = Vec::new();
    let mut depth = 0usize;
    let mut reminder_start = None;
    for (offset, token) in tokens.iter().enumerate() {
        match token.raw.as_str() {
            "(" => {
                if depth == 0 {
                    reminder_start = Some(from + offset);
                }
                depth += 1;
            }
            ")" => {
                depth = depth.saturating_sub(1);
                // A reminder opening right after a sentence belongs to it.
                if depth == 0 && reminder_start.is_some() && ends.last() == reminder_start.as_ref()
                {
                    *ends.last_mut().expect("checked last end") = from + offset + 1;
                }
            }
            "." if depth == 0 => ends.push(from + offset + 1),
            _ => {}
        }
    }
    ends
}

/// Whether one action of `effects` names the observation by a form only an
/// observation answers: the rest, the other card, the revealed cards, the
/// cards VERBed this way, a choice from among them, or a restated query.
/// A bare `it|them|that card|those cards` may also name a triggering
/// event's card, which an independent program step already reads.
fn effects_name_observation_explicitly(effects: &[LocalEffectNode]) -> bool {
    let explicit = |operand: &CardOperandNode| match operand {
        CardOperandNode::Reference(reference) => !matches!(
            reference,
            CardCollectionReferenceNode::Selected | CardCollectionReferenceNode::Antecedent
        ),
        CardOperandNode::Selection(_) | CardOperandNode::RestatedAntecedent { .. } => true,
        _ => false,
    };
    effects.iter().any(|effect| match effect {
        LocalEffectNode::CardAction(
            CardActionNode::Move { cards, .. }
            | CardActionNode::Reveal(cards)
            | CardActionNode::Permit(CardPermissionNode { cards, .. }),
        ) => explicit(cards),
        LocalEffectNode::CardAction(CardActionNode::Choose(_)) => true,
        LocalEffectNode::OptionalSequence(body) => {
            effects_name_observation_explicitly(&body.effects)
        }
        _ => false,
    })
}

/// `PRODUCER. Put that card into your hand and the rest into your graveyard.`
/// after an `If you do,` outcome or a `you may` permission: the sentences
/// that only act on the cards the governed sentence observed belong to the
/// same governed sequence (CR 608.2c). They read that observation as one
/// binding scope; when the producer is not performed nothing was observed
/// and they would do nothing, so the governed reading is exact. The longest
/// run of such sentences is read; a sentence with any other action (or one
/// the shared sequence does not read) ends the run and stays an independent
/// program step. Where the frame names a triggering event's card, a sentence
/// joins only when it also names the observation explicitly (`the rest`,
/// `from among them`): a bare pronoun there may name the event's card. `None`
/// consumes nothing: the governed sentence observes no cards, or no
/// following sentence only reads them.
pub(in crate::oracle::canonical) fn try_recognize_observed_card_continuation(
    cursor: &mut OracleTokenCursor<'_>,
    body_end: usize,
    ability_end: usize,
    mut read: impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<EffectSequenceNode>,
) -> Option<EffectSequenceNode> {
    if ability_end <= body_end {
        return None;
    }
    let event_card = cursor
        .binding_environment()
        .is_some_and(|environment| environment.frame.event_card.is_some());
    let mut alone = cursor.clone();
    let own = alone.bounded(body_end, &mut read).ok()?;
    if !effects_observe_cards(&own.effects) {
        return None;
    }
    let mut best: Option<(OracleTokenCursor<'_>, EffectSequenceNode)> = None;
    let mut start = body_end;
    let mut read_effects = own.effects.len();
    for end in following_sentence_ends(cursor, body_end, ability_end) {
        // An outcome connector (`If you don't,`, `Otherwise,`, `When you
        // do,`) opens the complementary or reflexive block, never a reader.
        let sentence = cursor.token_slice(start, end);
        let word = |offset: usize, expected: &str| {
            sentence
                .get(offset)
                .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
        };
        if word(0, "otherwise")
            || ((word(0, "if") || word(0, "when"))
                && word(1, "you")
                && ["do", "don't", "don\u{2019}t", "didn't", "didn\u{2019}t"]
                    .iter()
                    .any(|form| word(2, form)))
        {
            break;
        }
        start = end;
        let mut trial = cursor.clone();
        trial.enter("program.observed-card-continuation");
        let Ok(extended) = trial.bounded(end, &mut read) else {
            break;
        };
        let continues = extended.effects.len() > read_effects
            && extended.effects[..own.effects.len()] == own.effects[..]
            && effects_read_only_observed_cards(&extended.effects[read_effects..])
            && (!event_card
                || effects_name_observation_explicitly(&extended.effects[read_effects..]));
        if !continues {
            break;
        }
        read_effects = extended.effects.len();
        best = Some((trial, extended));
    }
    let (trial, extended) = best?;
    *cursor = trial;
    Some(extended)
}

#[cfg(test)]
#[path = "card_action_outcome_tests.rs"]
mod outcome_tests;
