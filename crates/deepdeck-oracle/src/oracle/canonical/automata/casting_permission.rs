//! Static player permissions share one frame (CR 609.3, 601.2, 113.6):
//!
//! ```text
//! Permission := ACTOR "may" ACTION [MANNER] [CONDITION] "." [REMINDER]
//! ACTION     := ("cast" | "play") COLLECTION [ORIGIN [ADDITIONAL]] [BASE-COST]
//!                                                               allowances
//!             | "look" "at" LIBRARY-TOP "any" "time"
//!             | "cast" SOURCE ["from" ZONE]                          self cast
//!             | "exert" SOURCE "as" PRONOUN "attacks"                CR 701.43
//!             | "have" SOURCE "assign" ... "as" "though" ... "weren't" "blocked"
//!             | "pay" MANA "rather" "than" "pay" "the" "mana" "cost" "for" SPELLS
//!             | "choose" "not" "to" "untap" SOURCE "during" "your" "untap" "step"
//!             | "activate" "abilities" "of" PERMANENTS
//!               "as" "though" ("it" | "they" | "those" NOUN) "had" "haste"
//! MANNER     := "as" "though" ("it" | "they") "had" "flash"         CR 702.8a
//! CONDITION  := ("if" | "as" "long" "as") STATIC-CONDITION          CR 611.3a
//! ADDITIONAL := "by" GERUND-COST "in" "addition" "to" ["paying"]
//!               ("their" | "its") "other" "costs"             CR 601.2f, 118.8
//! ORIGIN     += "from" "among" "cards" ["you" "own"] "exiled" "with" SOURCE
//!                                                               CR 607.2a
//! FOLLOW-UP  := ALLOWANCE "to" "cast" "those" "spells" "."          CR 609.4b
//!             | "If" "you" "cast" "a" "spell" "this" "way" ","
//!               "you" "may" "cast" "it" "as" "though" "it" "had" "flash" "."
//! ```
//!
//! A gerund cost (`paying 1 life`, `sacrificing a nonland permanent`,
//! `removing a counter from a creature you control`) is the shared payment
//! action read with its verb in the base form: the cost reader, its operand
//! queries and its quantities are the ones activation and resolution costs
//! use. The follow-up sentence restates the timing manner of exactly the
//! spells this permission casts (CR 702.8a).
//!
//! Actor, action lemma, operand, origin, base-cost policy, timing manner and
//! condition are independent children: the action lemma comes from the verb
//! lexicon, the operands from the shared source, collection, zone, mana and
//! condition readers. Once a lemma and its source operand are read, the
//! frame owns every later failure.
use super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::*;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastingPermissionActorNode {
    Controller,
    Set(PlayerSetReferenceNode),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastingBaseCostPolicyNode {
    Printed,
    WithoutManaCost,
}

/// Which matching spells a cast permission covers: each of them, or only the
/// first one the actor casts in each turn (a spell-history ordinal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PermittedSpellScopeNode {
    Each,
    FirstEachTurn,
    /// `a SPELL` / `an A or B spell`: one spell for each use of the
    /// permission; only a once-per-turn window gives it a meaning.
    One,
}

/// When a static permission may be used (CR 611.3a): always, only during
/// its controller's turns, or once during each of them (a per-source usage
/// counter the runtime keeps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PermissionTurnWindowNode {
    Always,
    DuringYourTurns,
    OnceDuringYourTurns,
    /// `Once each turn,`: one use in each turn, whoever's turn it is.
    OnceEachTurn,
}

impl PermissionTurnWindowNode {
    /// The window counts its uses: one each turn (CR 611.3a).
    pub(in crate::oracle::canonical) fn once_each_turn(self) -> bool {
        matches!(self, Self::OnceDuringYourTurns | Self::OnceEachTurn)
    }

    /// The window is open only during its controller's turns.
    pub(in crate::oracle::canonical) fn controller_turns_only(self) -> bool {
        matches!(self, Self::DuringYourTurns | Self::OnceDuringYourTurns)
    }
}

/// One permitted action. `cast` reads the shared spell query; `play` reads
/// the shared object query in the card domain (CR 305.1 lands, 601 spells).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PermittedActionNode {
    Cast {
        spells: SpellCastQueryNode,
        scope: PermittedSpellScopeNode,
    },
    Play {
        cards: ObjectPredicate,
    },
}

/// Where the permitted objects are. Without `from`, spells are cast from
/// their usual zone, the hand (CR 601.2a, 601.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PermissionOriginNode {
    UsualZone,
    Zone(CardZoneName),
    /// `from the top of your library`: only the top card (CR 401.2).
    LibraryTop,
    /// `[from among] cards [you own] exiled with SOURCE` (CR 607.2a): the
    /// cards a linked ability of the source exiled, in any player's exile;
    /// `owned` keeps only those the permission's holder owns (CR 108.3).
    LinkedExile {
        owned: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastingPermissionNode {
    pub actor: CastingPermissionActorNode,
    pub actions: Vec<PermittedActionNode>,
    pub origin: PermissionOriginNode,
    pub base_cost: CastingBaseCostPolicyNode,
    /// `as though it/they had flash` (CR 702.8a timing for these spells).
    pub as_though_flash: bool,
    /// `[Once] during each of your turns,` before the actor.
    pub window: PermissionTurnWindowNode,
    /// `by GERUND COST in addition to paying their other costs` (CR 601.2f,
    /// 118.8): one more cost of each spell cast through the permission.
    pub additional_cost: Option<PaymentActionNode>,
    /// `Mana of any type can be spent to cast those spells.` (CR 609.4b):
    /// the spending allowance of the casts this permission allows.
    pub spending: Option<ManaSpendAllowanceNode>,
}

/// A static permission: an action allowance, the hidden-zone look
/// allowance, or a permission whose operand is the ability's own source.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum PlayerPermissionNode {
    Act(CastingPermissionNode),
    LookAtLibraryTopAnyTime {
        actor: CastingPermissionActorNode,
    },
    /// `you may look at face-down creatures you don't control any time` (CR
    /// 708.5): a hidden-information grant over the face-down permanents of
    /// a shared battlefield collection.
    LookAtFaceDownAnyTime {
        actor: CastingPermissionActorNode,
        objects: ObjectQueryNode,
    },
    /// `you may cast SOURCE [from ZONE] [as though it had flash] [CONDITION]`
    /// (CR 601.3, 702.8a): the card's own casting permission, functioning
    /// from the zone it names (CR 113.6).
    CastSelf(SelfCastPermissionNode),
    /// `you may exert SOURCE as it attacks. [When you do, PROGRAM.]` (CR
    /// 701.43, 508.1g): an option of the attack declaration and the
    /// reflexive ability linked to it (CR 603.12).
    ExertAsAttacks {
        reflexive: Option<EffectProgramNode>,
    },
    /// `you may have SOURCE assign its combat damage as though it weren't
    /// blocked` (CR 510.1c-d).
    AssignCombatDamageAsThoughUnblocked,
    /// `you may pay MANA rather than pay the mana cost for [a] SPELLS you
    /// cast [from ZONE]` (CR 118.9): an alternative cost for each matching
    /// spell, or for one spell per use (`a SPELL`) of a once-each-turn
    /// `window`. The spell predicate keeps its cast origin member.
    AlternativeManaCost {
        cost: ManaCostNode,
        spells: ObjectPredicate,
        one: bool,
        window: PermissionTurnWindowNode,
    },
    /// `you may choose not to untap SOURCE during your untap step` (CR
    /// 502.3).
    MayChooseNotToUntap,
    /// `you may activate abilities of PERMANENTS as though those creatures
    /// had haste` (CR 302.6): their tap-symbol costs ignore summoning
    /// sickness for the permission's holder.
    ActivateAsThoughHaste {
        objects: ObjectQueryNode,
    },
    /// `you may activate [the] CLASS abilities [of PERMANENTS|SOURCE] any
    /// time you could cast an instant` / `twice each turn rather than only
    /// once` (CR 602.5d, 606.3): a timing or per-turn allowance over a
    /// keyword class of activated abilities. `own_source` is the source's
    /// own abilities (`her loyalty abilities`, `loyalty abilities of NAME`).
    ActivationAllowance {
        abilities: ActivatedAbilityPopulationNode,
        own_source: bool,
        allowance: ActivationAllowanceNode,
    },
    /// `PERMISSION, and you may PERMISSION`: allowances granted together by
    /// one static ability, in written order.
    Conjoined(Vec<PlayerPermissionNode>),
    /// `you|players may spend MANA as though it were ... [SCOPE]` (CR
    /// 609.4b): a spending allowance of the holder (the source's controller
    /// or every player) over the payments its scope names.
    SpendManaAsThough {
        holder: SpendAllowanceHolder,
        allowance: ManaSpendAllowanceNode,
        scope: SpendAllowanceScope,
    },
}

/// Who may spend mana under a spending allowance (CR 609.4b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpendAllowanceHolder {
    /// `you may`: the source's controller.
    Controller,
    /// `players may`: every player.
    EachPlayer,
}

/// The payments a spending allowance covers (CR 609.4b).
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum SpendAllowanceScope {
    /// No scope: every payment of mana, spells and abilities alike.
    EveryPayment,
    /// `to cast SPELLS`: the costs of the matching spells the holder casts.
    Spells(ObjectPredicate),
    /// `to activate abilities of PERMANENTS`: the activation costs of the
    /// abilities of the matching permanents.
    Activations(ObjectQueryNode),
}

/// What an activation allowance changes for its abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActivationAllowanceNode {
    /// `[on any player's turn] any time you could cast an instant`: instant
    /// timing instead of the class's sorcery timing (CR 307.1, 606.3).
    InstantTiming,
    /// `twice each turn rather than only once`: this many more uses of the
    /// class's once-each-turn limit (CR 606.3).
    AdditionalUsesEachTurn(u32),
}

/// The source card's own casting permission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SelfCastPermissionNode {
    /// `from ZONE`; `None` is the usual zone, the hand (CR 601.2a).
    pub origin: Option<CardZoneName>,
    /// `from ZONE or from ZONE`: the second zone the permission functions
    /// from (CR 113.6, 601.3b).
    pub alternative_origin: Option<CardZoneName>,
    /// `as though it had flash` (CR 702.8a).
    pub as_though_flash: bool,
    /// `if you pay MANA more to cast it`: the cost increase of casting the
    /// spell through the timing manner (CR 601.2f).
    pub timing_cost: Option<ManaCostNode>,
    /// `if CONDITION` / `as long as CONDITION` (CR 611.3a).
    pub condition: Option<ConditionNode>,
    /// `using its KEYWORD ability`: only casts that use that casting
    /// keyword's alternative cost are permitted (CR 702.103a for bestow).
    pub using_keyword: Option<super::CastingKeyword>,
    /// `If you cast it any time a sorcery couldn't have been cast, the
    /// controller of the permanent it becomes sacrifices it at the beginning
    /// of the next cleanup step.` (CR 603.7, 514.3a).
    pub off_timing_sacrifice: bool,
}

pub(in crate::oracle::canonical) enum CastingPermissionRecognition {
    NotClaimed,
    RejectedEnvelope(MachineFailure),
    FailedCommitted(MachineFailure),
    Parsed(PlayerPermissionNode),
}

fn peek_is(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

fn recognize_permission_actor(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CastingPermissionActorNode> {
    cursor.enter("permission.actor");
    if peek_is(cursor, 0, "you") {
        cursor.consume("you")?;
        Ok(CastingPermissionActorNode::Controller)
    } else if peek_is(cursor, 0, "any") && peek_is(cursor, 1, "player") {
        // `Any player may`: the permission is held by each player.
        cursor.consume_phrase(&["any", "player"])?;
        Ok(CastingPermissionActorNode::Set(
            PlayerSetReferenceNode::EachPlayer,
        ))
    } else {
        Ok(CastingPermissionActorNode::Set(
            recognize_player_set_reference(cursor)?,
        ))
    }
}

/// `the first SPELLS you cast each turn`: a singular spell-history ordinal
/// whose caster relation must be the permission actor.
fn recognize_first_spell_each_turn(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<SpellCastQueryNode> {
    cursor.enter("permission.cast.ordinal-head");
    cursor.consume("the")?;
    let ordinal = recognize_ordinal_atom(cursor)?;
    cursor.enter("permission.cast.ordinal-value");
    cursor.require(
        ordinal == 1,
        "the first spell each turn; later spell-history ordinals are not represented",
    )?;
    cursor.enter("permission.cast.ordinal-query");
    let spells = recognize_spell_cast_collection(cursor)?;
    cursor.enter("permission.cast.ordinal-caster");
    cursor.require(
        actor == CastingPermissionActorNode::Controller
            && spells.caster == Some(SpellCasterScope::AbilityController),
        "the permission actor as the caster of the counted spells",
    )?;
    cursor.enter("permission.cast.ordinal-period");
    cursor.consume_phrase(&["each", "turn"])?;
    Ok(SpellCastQueryNode {
        predicate: spells.predicate,
        caster: None,
    })
}

fn recognize_permitted_action(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<PermittedActionNode> {
    cursor.enter("permission.action.verb");
    if peek_is(cursor, 0, "cast") {
        cursor.consume("cast")?;
        cursor.enter("permission.cast.spell-query");
        if peek_is(cursor, 0, "the") {
            return Ok(PermittedActionNode::Cast {
                spells: recognize_first_spell_each_turn(cursor, actor)?,
                scope: PermittedSpellScopeNode::FirstEachTurn,
            });
        }
        // `an Aura or Equipment spell`: one spell per use of the permission.
        let one = peek_is(cursor, 0, "a") || peek_is(cursor, 0, "an");
        if one {
            cursor.enter("permission.cast.article");
            let article = if peek_is(cursor, 0, "a") { "a" } else { "an" };
            consume_word(cursor, article)?;
        }
        return Ok(PermittedActionNode::Cast {
            spells: recognize_spell_cast_collection(cursor)?,
            scope: if one {
                PermittedSpellScopeNode::One
            } else {
                PermittedSpellScopeNode::Each
            },
        });
    }
    cursor.consume("play")?;
    cursor.enter("permission.play.card-query");
    let query = recognize_object_collection(cursor)?;
    cursor.enter("permission.play.card-domain");
    cursor.require(
        !query.exclude_source
            && query.controller.is_none()
            && query.predicate.has_nominal_head()
            && query.predicate.supports_domain(ObjectKind::Card),
        "a card collection without a battlefield controller relation",
    )?;
    Ok(PermittedActionNode::Play {
        cards: query.predicate,
    })
}

/// `cast A`, `play B and cast C`: one connector per extra action. A failed
/// continuation is not consumed, so its `and` stays with the parent.
fn recognize_permitted_actions(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<Vec<PermittedActionNode>> {
    let mut actions = vec![recognize_permitted_action(cursor, actor)?];
    while peek_is(cursor, 0, "and") && (peek_is(cursor, 1, "cast") || peek_is(cursor, 1, "play")) {
        cursor.enter("permission.action.connector");
        cursor.consume("and")?;
        actions.push(recognize_permitted_action(cursor, actor)?);
    }
    Ok(actions)
}

fn recognize_permission_origin(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<PermissionOriginNode> {
    cursor.enter("permission.origin.relation");
    cursor.consume("from")?;
    let possessive = match actor {
        CastingPermissionActorNode::Controller => "your",
        CastingPermissionActorNode::Set(_) => "their",
    };
    if peek_is(cursor, 0, "the") {
        cursor.enter("permission.origin.library-top");
        cursor.consume_phrase(&["the", "top", "of", possessive])?;
        let zone = recognize_card_zone_atom(cursor)?;
        cursor.require(zone == CardZoneName::Library, "the top of a library")?;
        return Ok(PermissionOriginNode::LibraryTop);
    }
    if peek_is(cursor, 0, "among") {
        cursor.enter("permission.origin.linked-exile");
        cursor.require(
            actor == CastingPermissionActorNode::Controller,
            "the controller of the exiling source as the holder of the permission",
        )?;
        cursor.consume("among")?;
        let owned = recognize_linked_exile_card_set(cursor)?;
        return Ok(PermissionOriginNode::LinkedExile { owned });
    }
    cursor.enter("permission.origin.zone");
    if !peek_is(cursor, 0, "exile") {
        cursor.consume(possessive)?;
    }
    Ok(PermissionOriginNode::Zone(recognize_card_zone_atom(
        cursor,
    )?))
}

/// The singular ordinal head is resumed by `it`, a plural collection by
/// `they`; every action of the list shares one pronoun.
fn manner_pronoun(actions: &[PermittedActionNode]) -> &'static str {
    let singular = actions.iter().all(|action| {
        matches!(
            action,
            PermittedActionNode::Cast {
                scope: PermittedSpellScopeNode::FirstEachTurn | PermittedSpellScopeNode::One,
                ..
            }
        )
    });
    if singular { "it" } else { "they" }
}

/// `look at the top card of your library any time`. The shared library-top
/// operand owns its quantity and owner; this frame owns the time allowance.
fn recognize_look_permission(
    cursor: &mut OracleTokenCursor<'_>,
    actor: CastingPermissionActorNode,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.look.verb");
    cursor.consume_phrase(&["look", "at"])?;
    cursor.enter("permission.look.object");
    let top = match try_recognize_card_library_top(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::NotClaimed => {
            let objects = recognize_face_down_look_objects(cursor)?;
            cursor.enter("permission.look.timing");
            cursor.consume_phrase(&["any", "time"])?;
            return Ok(PlayerPermissionNode::LookAtFaceDownAnyTime { actor, objects });
        }
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    cursor.require(
        top.count == NumericExpression::from(1),
        "exactly the top card",
    )?;
    // `look at the top card of your library and at face-down creatures you
    // don't control any time`: two looked-at objects sharing one allowance,
    // one static ability granting both (CR 113.2c).
    if peek_is(cursor, 0, "and") && peek_is(cursor, 1, "at") {
        cursor.enter("permission.look.coordinated-object");
        cursor.consume_phrase(&["and", "at"])?;
        let objects = recognize_face_down_look_objects(cursor)?;
        cursor.enter("permission.look.timing");
        cursor.consume_phrase(&["any", "time"])?;
        return Ok(PlayerPermissionNode::Conjoined(vec![
            PlayerPermissionNode::LookAtLibraryTopAnyTime { actor },
            PlayerPermissionNode::LookAtFaceDownAnyTime { actor, objects },
        ]));
    }
    cursor.enter("permission.look.timing");
    cursor.consume_phrase(&["any", "time"])?;
    Ok(PlayerPermissionNode::LookAtLibraryTopAnyTime { actor })
}

/// `face-down creatures you don't control`: the shared battlefield
/// collection of a look allowance; only face-down permanents hide anything
/// (CR 708.5), so any other collection is refused.
fn recognize_face_down_look_objects(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectQueryNode> {
    cursor.enter("permission.look.face-down");
    let objects = recognize_object_collection(cursor)?;
    cursor.require(
        objects.denotes_battlefield_permanents()
            && predicate_requires_face_down(&objects.predicate),
        "the top card of a library or a collection of face-down permanents",
    )?;
    Ok(objects)
}

/// The body is a permission, not an effect executed when the permanent resolves.
/// The child borrows the original token cursor. A complete period terminates the
/// static envelope; conditional, temporary and later sentences are not claimed.
pub(in crate::oracle::canonical) fn try_recognize_casting_permission(
    cursor: &mut OracleTokenCursor<'_>,
) -> CastingPermissionRecognition {
    let mut trial = cursor.clone();
    let mut committed = false;
    let first = match recognize_permission_clause(&mut trial, &mut committed) {
        Ok(node) => node,
        Err(failure) if committed => {
            return CastingPermissionRecognition::FailedCommitted(failure);
        }
        Err(_) => return CastingPermissionRecognition::NotClaimed,
    };
    // `PERMISSION, and you may PERMISSION.`: one static ability granting
    // each permission (CR 113.2c). A second clause after a complete first
    // one belongs to this frame.
    let mut nodes = vec![first];
    while permission_conjunction_follows(&trial) {
        // `..., and you may cast them as though they had flash` (CR 702.8a):
        // the timing manner of the spells the preceding clause allows.
        if let Some(PlayerPermissionNode::Act(node)) = nodes.last_mut()
            && conjoined_flash_manner_follows(&trial)
        {
            if let Err(failure) = recognize_conjoined_flash_manner(&mut trial, node) {
                return CastingPermissionRecognition::FailedCommitted(failure);
            }
            continue;
        }
        // `..., and you may spend mana as though it were mana of any color to
        // cast those spells` (CR 609.4b): the allowance of the same casts.
        if let Some(PlayerPermissionNode::Act(node)) = nodes.last_mut()
            && conjoined_spending_follows(&trial)
        {
            if let Err(failure) = recognize_conjoined_spending(&mut trial, node) {
                return CastingPermissionRecognition::FailedCommitted(failure);
            }
            continue;
        }
        trial.enter("permission.conjunction");
        if peek_is(&trial, 0, ",") {
            if let Err(failure) = trial.consume(",") {
                return CastingPermissionRecognition::FailedCommitted(failure);
            }
        }
        if let Err(failure) = trial.consume("and") {
            return CastingPermissionRecognition::FailedCommitted(failure);
        }
        let mut second_committed = true;
        match recognize_permission_clause(&mut trial, &mut second_committed) {
            Ok(node) => nodes.push(node),
            Err(failure) => return CastingPermissionRecognition::FailedCommitted(failure),
        }
    }
    let mut node = if nodes.len() == 1 {
        nodes.pop().expect("one permission clause")
    } else {
        PlayerPermissionNode::Conjoined(nodes)
    };
    trial.enter("permission.complete-envelope");
    if let Err(failure) = trial
        .consume(".")
        .and_then(|_| recognize_permission_follow_ups(&mut trial, &mut node))
        .and_then(|_| recognize_permission_reminders(&mut trial, &node))
        .and_then(|_| trial.finish())
    {
        return CastingPermissionRecognition::RejectedEnvelope(failure);
    }
    *cursor = trial;
    CastingPermissionRecognition::Parsed(node)
}

/// One collection allowance clause (`you may play lands and cast spells from
/// your graveyard`) without its sentence envelope: the body of a temporary
/// rule a resolving effect creates (CR 611.2a), whose lifetime and sentence
/// boundary belong to that parent. Any other permission kind is refused.
pub(in crate::oracle::canonical) fn recognize_casting_permission_clause(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CastingPermissionNode> {
    let mut committed = false;
    match recognize_permission_clause(cursor, &mut committed)? {
        PlayerPermissionNode::Act(node) => Ok(node),
        _ => Err(cursor.fail("a play or cast allowance over a collection")),
    }
}

/// `[,] and you may cast them as though they had flash`. Pure lookahead.
fn conjoined_flash_manner_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = usize::from(peek_is(cursor, 0, ","));
    CONJOINED_FLASH_MANNER
        .iter()
        .enumerate()
        .all(|(at, word)| peek_is(cursor, offset + at, word))
}

const CONJOINED_FLASH_MANNER: [&str; 10] = [
    "and", "you", "may", "cast", "them", "as", "though", "they", "had", "flash",
];

/// The manner restates the spells of one collection allowance, once.
fn recognize_conjoined_flash_manner(
    cursor: &mut OracleTokenCursor<'_>,
    permission: &mut CastingPermissionNode,
) -> MachineResult<()> {
    cursor.enter("permission.conjunction.flash-manner");
    cursor.require(
        !permission.as_though_flash
            && permission
                .actions
                .iter()
                .all(|action| matches!(action, PermittedActionNode::Cast { .. })),
        "a flash manner stated once, for spells the permission casts",
    )?;
    if peek_is(cursor, 0, ",") {
        cursor.consume(",")?;
    }
    consume_words(cursor, &CONJOINED_FLASH_MANNER)?;
    permission.as_though_flash = true;
    Ok(())
}

/// `[,] and you may spend`. Pure lookahead.
fn conjoined_spending_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = usize::from(peek_is(cursor, 0, ","));
    ["and", "you", "may", "spend"]
        .iter()
        .enumerate()
        .all(|(at, word)| peek_is(cursor, offset + at, word))
}

fn recognize_conjoined_spending(
    cursor: &mut OracleTokenCursor<'_>,
    permission: &mut CastingPermissionNode,
) -> MachineResult<()> {
    cursor.enter("permission.conjunction.spending");
    require_linked_exile_spending(cursor, permission)?;
    if peek_is(cursor, 0, ",") {
        cursor.consume(",")?;
    }
    cursor.consume("and")?;
    permission.spending = Some(recognize_spending_clause(cursor)?);
    Ok(())
}

/// A spending allowance is stated once, for spells the permission casts from
/// the linked exile.
fn require_linked_exile_spending(
    cursor: &OracleTokenCursor<'_>,
    permission: &CastingPermissionNode,
) -> MachineResult<()> {
    cursor.require(
        permission.spending.is_none()
            && matches!(permission.origin, PermissionOriginNode::LinkedExile { .. })
            && permission
                .actions
                .iter()
                .any(|action| matches!(action, PermittedActionNode::Cast { .. })),
        "one spending allowance of the spells cast from the linked exile",
    )
}

/// `[,] and you may` / `[,] and PLAYERS may` after a complete clause.
fn permission_conjunction_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = usize::from(peek_is(cursor, 0, ","));
    peek_is(cursor, offset, "and")
        && peek_is(cursor, offset + 1, "you")
        && peek_is(cursor, offset + 2, "may")
}

/// One `ACTOR may ACTION ...` clause of a collection allowance or of the
/// look allowance. `committed` becomes true once a word only this frame
/// reads (an origin, a base-cost policy, a manner, `look at`) is read.
fn recognize_permission_clause(
    trial: &mut OracleTokenCursor<'_>,
    committed: &mut bool,
) -> MachineResult<PlayerPermissionNode> {
    let actor = recognize_permission_actor(trial)?;
    trial.enter("permission.future-allowance");
    trial.consume("may")?;
    if peek_is(trial, 0, "look") && peek_is(trial, 1, "at") {
        // `may look at` selects the look allowance of this frame.
        *committed = true;
        return recognize_look_permission(trial, actor);
    }
    // `cast|play cards exiled with SOURCE` (CR 607.2a, 116.2a): the cards
    // themselves are the operand. Playing one is casting it or, for a land
    // card, playing it as a land.
    let linked = (peek_is(trial, 0, "cast") || peek_is(trial, 0, "play"))
        && linked_exile_card_set_starts(trial, 1);
    let (actions, linked) = if linked {
        *committed = true;
        trial.enter("permission.linked-exile.action");
        trial.require(
            actor == CastingPermissionActorNode::Controller,
            "the controller of the exiling source as the holder of the permission",
        )?;
        let play = peek_is(trial, 0, "play");
        trial.advance_to(trial.position() + 1)?;
        let owned = recognize_linked_exile_card_set(trial)?;
        let mut actions = vec![PermittedActionNode::Cast {
            spells: SpellCastQueryNode {
                predicate: ObjectPredicate::ObjectKind(ObjectKind::Spell),
                caster: None,
            },
            scope: PermittedSpellScopeNode::Each,
        }];
        if play {
            actions.push(PermittedActionNode::Play {
                cards: ObjectPredicate::CardType(ObjectCardType::Land),
            });
        }
        (actions, Some(PermissionOriginNode::LinkedExile { owned }))
    } else {
        (recognize_permitted_actions(trial, actor)?, None)
    };
    trial.enter("permission.origin");
    let origin = if let Some(origin) = linked {
        origin
    } else if peek_is(trial, 0, "from") {
        // A stated origin is explicit semantic selection of this frame,
        // not cursor progress or a diagnostic-state naming convention.
        *committed = true;
        recognize_permission_origin(trial, actor)?
    } else {
        trial.require(
            peek_is(trial, 0, "without") || peek_is(trial, 0, "as"),
            "a source zone, a base-cost policy or a timing manner",
        )?;
        PermissionOriginNode::UsualZone
    };
    trial.enter("permission.additional-cost");
    // An additional cost belongs to a permission naming where its spells
    // are cast from; the usual zone has its own casting rules.
    let additional_cost = if peek_is(trial, 0, "by") && origin != PermissionOriginNode::UsualZone {
        *committed = true;
        Some(recognize_permission_additional_cost(trial, &actions)?)
    } else {
        None
    };
    trial.enter("permission.base-cost");
    let base_cost = if peek_is(trial, 0, "without") {
        *committed = true;
        // The possessive agrees with the permitted spells: `its mana cost`
        // for one spell, `their mana costs` for a collection.
        let (possessive, costs) = if manner_pronoun(&actions) == "it" {
            ("its", "cost")
        } else {
            ("their", "costs")
        };
        trial.consume_phrase(&["without", "paying", possessive, "mana", costs])?;
        CastingBaseCostPolicyNode::WithoutManaCost
    } else {
        CastingBaseCostPolicyNode::Printed
    };
    trial.enter("permission.timing");
    let conjoined = peek_is(trial, 0, "and") && peek_is(trial, 1, "as");
    let as_though_flash = conjoined || peek_is(trial, 0, "as");
    if as_though_flash {
        *committed = true;
        if conjoined {
            trial.consume("and")?;
        }
        trial.consume_phrase(&["as", "though", manner_pronoun(&actions), "had", "flash"])?;
    }
    Ok(PlayerPermissionNode::Act(CastingPermissionNode {
        window: PermissionTurnWindowNode::Always,
        actor,
        actions,
        origin,
        base_cost,
        as_though_flash,
        additional_cost,
        spending: None,
    }))
}

/// The payment verbs a permission's gerund cost may name. The verb lexicon
/// owns their forms; the shared cost reader owns their operands.
const PERMISSION_COST_LEMMAS: [VerbLemma; 5] = [
    VerbLemma::Pay,
    VerbLemma::Sacrifice,
    VerbLemma::Remove,
    VerbLemma::Discard,
    VerbLemma::Exile,
];

/// `by GERUND COST in addition to [paying] their|its other costs` (CR
/// 601.2f, 118.8). The gerund is the shared payment action with its verb in
/// the base form (`paying 1 life` reads as `pay 1 life`); one action, never
/// a list. An alternative cost (`rather than`) of a collection permission
/// is refused explicitly.
fn recognize_permission_additional_cost(
    cursor: &mut OracleTokenCursor<'_>,
    actions: &[PermittedActionNode],
) -> MachineResult<PaymentActionNode> {
    cursor.enter("permission.additional-cost.verb");
    cursor.consume("by")?;
    let lemma = cursor
        .peek()
        .and_then(|raw| lookup_verb(raw, &PERMISSION_COST_LEMMAS))
        .filter(|(_, forms)| forms.contains(&VerbForm::PresentParticiple))
        .map(|(entry, _)| entry.lemma);
    let lemma = cursor.require_value(
        lemma,
        "a payment verb in its -ing form (`paying`, `sacrificing`, `removing`)",
    )?;
    cursor.enter("permission.additional-cost.action");
    let tokens = elided_verb_tokens_in_form(cursor, cursor.position(), lemma, VerbForm::Base);
    let mut view = cursor.with_tokens(&tokens);
    let sequence = recognize_cost_sequence(
        &mut view,
        CostListGrammar {
            comma: false,
            and: false,
        },
    )?;
    let end = view.position();
    cursor.advance_to(end)?;
    let Ok([action]) = <[PaymentActionNode; 1]>::try_from(sequence.costs) else {
        return Err(cursor.fail("one payment action"));
    };
    cursor.enter("permission.additional-cost.relation");
    cursor.require(
        !peek_is(cursor, 0, "rather"),
        "an additional cost (`in addition to`); an alternative cost of a collection permission is not represented",
    )?;
    cursor.consume_phrase(&["in", "addition", "to"])?;
    if peek_is(cursor, 0, "paying") {
        cursor.consume("paying")?;
    }
    let possessive = if manner_pronoun(actions) == "it" {
        "its"
    } else {
        "their"
    };
    cursor.consume_phrase(&[possessive, "other", "costs"])?;
    Ok(action)
}

/// `If you cast a spell this way, you may cast it as though it had flash.`
/// (CR 702.8a): the timing manner of exactly the spells the permission
/// casts, stated by the sentence after it. Pure lookahead.
fn flash_follow_up_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    FLASH_FOLLOW_UP
        .iter()
        .enumerate()
        .all(|(offset, word)| peek_is(cursor, offset, word))
}

const FLASH_FOLLOW_UP: [&str; 17] = [
    "if", "you", "cast", "a", "spell", "this", "way", ",", "you", "may", "cast", "it", "as",
    "though", "it", "had", "flash",
];

/// The follow-up sentences that amend a collection allowance, after its
/// terminator. Each is read once; the cast actions must exist and the
/// manner must not be stated twice.
fn recognize_permission_follow_ups(
    cursor: &mut OracleTokenCursor<'_>,
    node: &mut PlayerPermissionNode,
) -> MachineResult<()> {
    let PlayerPermissionNode::Act(permission) = node else {
        return Ok(());
    };
    // `Mana of any type can be spent to cast those spells.` / `You may
    // spend mana as though it were mana of any color to cast those spells.`
    // (CR 609.4b): the shared spending clause over this permission's casts.
    let active_spending =
        peek_is(cursor, 0, "you") && peek_is(cursor, 1, "may") && peek_is(cursor, 2, "spend");
    if active_spending || mana_spend_allowance_starts(cursor) {
        cursor.enter("permission.follow-up.spending");
        require_linked_exile_spending(cursor, permission)?;
        permission.spending = Some(recognize_spending_clause(cursor)?);
        return cursor.consume(".");
    }
    if !flash_follow_up_starts(cursor) {
        return Ok(());
    }
    cursor.enter("permission.follow-up.flash");
    cursor.require(
        !permission.as_though_flash
            && permission
                .actions
                .iter()
                .any(|action| matches!(action, PermittedActionNode::Cast { .. })),
        "a flash manner stated once, for spells the permission casts",
    )?;
    consume_words(cursor, &FLASH_FOLLOW_UP)?;
    cursor.consume(".")?;
    permission.as_though_flash = true;
    Ok(())
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
}

fn consume_word(cursor: &mut OracleTokenCursor<'_>, expected: &str) -> MachineResult<()> {
    cursor.require(word_is(cursor, 0, expected), expected)?;
    cursor.advance_to(cursor.position() + 1)
}

fn consume_words(cursor: &mut OracleTokenCursor<'_>, words: &[&str]) -> MachineResult<()> {
    words.iter().try_for_each(|word| consume_word(cursor, word))
}

/// `(You may cast it|them any time you could cast an instant.)`: the
/// glossary of the flash manner (CR 702.8a), read only after a permission
/// that grants it.
fn recognize_flash_timing_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    pronoun: &str,
) -> MachineResult<()> {
    cursor.enter("permission.reminder.flash-timing");
    consume_words(
        cursor,
        &[
            "(", "you", "may", "cast", pronoun, "any", "time", "you", "could", "cast", "an",
            "instant", ".", ")",
        ],
    )
}

/// The glossary of a library-top allowance (CR 401.2, 305.2, 601.2): a cast
/// keeps the spell's timing and costs (`(Do this only any time you could
/// cast that creature spell. You still pay the spell's costs.)`), a land is
/// played with an available land play (`(You can play a land this way only
/// if you have an available land play remaining.)`). Each sentence explains
/// an action the permission grants; nothing else is read.
fn recognize_library_top_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    permission: &CastingPermissionNode,
) -> MachineResult<()> {
    cursor.enter("permission.reminder.library-top");
    consume_word(cursor, "(")?;
    let casts = permission
        .actions
        .iter()
        .any(|action| matches!(action, PermittedActionNode::Cast { .. }));
    let plays_lands = permission.actions.iter().any(|action| {
        matches!(
            action,
            PermittedActionNode::Play {
                cards: ObjectPredicate::CardType(ObjectCardType::Land)
            }
        )
    });
    if word_is(cursor, 0, "do") {
        cursor.require(casts, "a timing reminder of a cast allowance")?;
        consume_words(
            cursor,
            &[
                "do", "this", "only", "any", "time", "you", "could", "cast", "that",
            ],
        )?;
        // `that creature spell`: the reminder may name the card type of
        // the permitted spells.
        if !word_is(cursor, 0, "spell") {
            cursor.require(
                cursor.peek().is_some_and(|raw| {
                    crate::oracle::characteristic_vocabulary::lookup_card_type(
                        raw,
                        crate::oracle::characteristic_vocabulary::AcceptedForms::SingularOnly,
                    )
                    .is_some()
                }),
                "the card type of the permitted spell",
            )?;
            cursor.advance_to(cursor.position() + 1)?;
        }
        consume_words(
            cursor,
            &[
                "spell", ".", "you", "still", "pay", "the", "spell's", "costs", ".", ")",
            ],
        )
    } else {
        cursor.require(plays_lands, "a land-play reminder of a land allowance")?;
        consume_words(
            cursor,
            &[
                "you",
                "can",
                "play",
                "a",
                "land",
                "this",
                "way",
                "only",
                "if",
                "you",
                "have",
                "an",
                "available",
                "land",
                "play",
                "remaining",
                ".",
                ")",
            ],
        )
    }
}

/// The object predicates a permission names (its spells or cards), in
/// written order: a characteristic-batch reminder after the permission must
/// describe a batch one of them uses (CR 207.2).
fn permission_predicates<'a>(node: &'a PlayerPermissionNode, out: &mut Vec<&'a ObjectPredicate>) {
    match node {
        PlayerPermissionNode::Act(permission) => {
            for action in &permission.actions {
                match action {
                    PermittedActionNode::Cast { spells, .. } => out.push(&spells.predicate),
                    PermittedActionNode::Play { cards } => out.push(cards),
                }
            }
        }
        PlayerPermissionNode::AlternativeManaCost { spells, .. }
        | PlayerPermissionNode::SpendManaAsThough {
            scope: SpendAllowanceScope::Spells(spells),
            ..
        } => out.push(spells),
        PlayerPermissionNode::SpendManaAsThough { .. } => {}
        PlayerPermissionNode::Conjoined(members) => {
            for member in members {
                permission_predicates(member, out);
            }
        }
        PlayerPermissionNode::LookAtLibraryTopAnyTime { .. }
        | PlayerPermissionNode::LookAtFaceDownAnyTime { .. }
        | PlayerPermissionNode::CastSelf(_)
        | PlayerPermissionNode::ExertAsAttacks { .. }
        | PlayerPermissionNode::AssignCombatDamageAsThoughUnblocked
        | PlayerPermissionNode::MayChooseNotToUntap
        | PlayerPermissionNode::ActivateAsThoughHaste { .. }
        | PlayerPermissionNode::ActivationAllowance { .. } => {}
    }
}

/// `(It won't untap during your next untap step.)` / `(An exerted creature
/// won't untap during your next untap step.)`: the glossary of exert (CR
/// 701.43b), read only after an exert permission.
fn recognize_exert_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("permission.reminder.exert");
    consume_word(cursor, "(")?;
    if word_is(cursor, 0, "it") {
        consume_word(cursor, "it")?;
    } else {
        consume_words(cursor, &["an", "exerted", "creature"])?;
    }
    consume_words(
        cursor,
        &[
            "won't", "untap", "during", "your", "next", "untap", "step", ".", ")",
        ],
    )
}

/// Reminder text explains a permission's own manner or terms (CR 207.2);
/// any other parenthetical is refused, never skipped.
fn recognize_permission_reminders(
    cursor: &mut OracleTokenCursor<'_>,
    node: &PlayerPermissionNode,
) -> MachineResult<()> {
    let flash_pronoun = match node {
        PlayerPermissionNode::Act(permission) if permission.as_though_flash => {
            Some(if manner_pronoun(&permission.actions) == "it" {
                "it"
            } else {
                "them"
            })
        }
        PlayerPermissionNode::CastSelf(permission) if permission.as_though_flash => Some("it"),
        _ => None,
    };
    let exert = matches!(node, PlayerPermissionNode::ExertAsAttacks { .. });
    let library_top = match node {
        PlayerPermissionNode::Act(permission)
            if permission.origin == PermissionOriginNode::LibraryTop =>
        {
            Some(permission)
        }
        _ => None,
    };
    while cursor.peek() == Some("(") {
        let checkpoint = cursor.checkpoint();
        if let Some(pronoun) = flash_pronoun
            && recognize_flash_timing_reminder(cursor, pronoun).is_ok()
        {
            continue;
        }
        cursor.rollback(checkpoint);
        if let Some(permission) = library_top
            && recognize_library_top_reminder(cursor, permission).is_ok()
        {
            continue;
        }
        cursor.rollback(checkpoint);
        if exert {
            recognize_exert_reminder(cursor)?;
            continue;
        }
        // `(Artifacts, legendaries, and Sagas are historic.)`: the shared
        // registry-driven batch reminder, matched against the batch the
        // permission's own spells or cards use (CR 700.6).
        cursor.enter("permission.reminder.characteristic-batch");
        let mut predicates = Vec::new();
        permission_predicates(node, &mut predicates);
        let predicate = ObjectPredicate::Union(predicates.into_iter().cloned().collect());
        recognize_optional_batch_reminder_for(cursor, &predicate)?;
    }
    Ok(())
}

/// What the source-operand children read besides tokens.
pub(in crate::oracle::canonical) struct SourcePermissionInputs<'a> {
    pub name_links: &'a [ResolvedNameLink],
    pub name_failure: Option<&'a NameResolutionFailure>,
}

type PermissionChild = fn(
    &mut OracleTokenCursor<'_>,
    &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode>;

/// The action child a `you may LEMMA` head selects, before any of it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum StaticPermissionKind {
    /// `cast SOURCE ...`: the card's own casting permission.
    SelfCast,
    /// `SOURCE has flash as long as|if CONDITION`: the card's own flash
    /// (CR 702.8a), the same timing permission as `you may cast SOURCE as
    /// though it had flash CONDITION`. Its envelope has no `you may`.
    SelfFlash,
    /// `exert SOURCE as it attacks`.
    Exert,
    /// `have SOURCE assign ... as though it weren't blocked`.
    UnblockedDamage,
    /// `choose not to untap SOURCE ...`.
    MayNotUntap,
    /// `pay MANA rather than pay the mana cost for SPELLS`.
    AlternativeManaCost,
    /// `activate abilities of PERMANENTS as though ... had haste`.
    ActivateAsThoughHaste,
    /// `spend MANA as though it were ... to cast SPELLS`.
    SpendManaAsThough,
    /// `activate [the|her] CLASS abilities ... any time you could cast an
    /// instant|twice each turn rather than only once`.
    ActivationAllowance,
}

impl StaticPermissionKind {
    fn child(self) -> PermissionChild {
        match self {
            Self::SelfCast => recognize_self_cast_permission,
            Self::SelfFlash => recognize_self_flash_statement,
            Self::Exert => recognize_exert_permission,
            Self::UnblockedDamage => recognize_unblocked_damage_permission,
            Self::MayNotUntap => recognize_may_not_untap_permission,
            Self::AlternativeManaCost => recognize_alternative_mana_cost_permission,
            Self::ActivateAsThoughHaste => recognize_haste_activation_permission,
            Self::SpendManaAsThough => recognize_spend_as_though_permission,
            Self::ActivationAllowance => recognize_activation_allowance_permission,
        }
    }
}

/// Selects the action child from the lexicon lemma after `you may` and the
/// operand head that lemma's frame requires (a source reference, `not`, or
/// the replaced mana cost). `None` leaves the head to the collection
/// allowances or to another frame.
pub(in crate::oracle::canonical) fn static_permission_kind(
    cursor: &OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> Option<StaticPermissionKind> {
    if self_flash_statement_starts(cursor, name_links, name_failure) {
        return Some(StaticPermissionKind::SelfFlash);
    }
    // `players may spend MANA as though ...`: an allowance every player
    // holds; no other permission is read with that actor.
    if peek_is(cursor, 0, "players") && peek_is(cursor, 1, "may") {
        let mut allowance = cursor.clone();
        return (allowance.advance_to(cursor.position() + 2).is_ok()
            && peek_is(&allowance, 0, "spend")
            && mana_spend_allowance_starts(&allowance))
        .then_some(StaticPermissionKind::SpendManaAsThough);
    }
    if !(peek_is(cursor, 0, "you") && peek_is(cursor, 1, "may")) {
        return None;
    }
    // `you may spend MANA as though ...`: the allowance head is the spent
    // mana and its manner, read by the shared allowance reader.
    let mut allowance = cursor.clone();
    if allowance.advance_to(cursor.position() + 2).is_ok()
        && peek_is(&allowance, 0, "spend")
        && mana_spend_allowance_starts(&allowance)
    {
        return Some(StaticPermissionKind::SpendManaAsThough);
    }
    let lemma = cursor
        .peek_ahead(2)
        .and_then(|raw| {
            lookup_verb(
                raw,
                &[
                    VerbLemma::Cast,
                    VerbLemma::Exert,
                    VerbLemma::Have,
                    VerbLemma::Pay,
                    VerbLemma::Choose,
                    VerbLemma::Activate,
                ],
            )
        })
        .filter(|(_, forms)| forms.contains(&VerbForm::Base))
        .map(|(entry, _)| entry.lemma)?;
    let source_follows = source_reference_starts_at(
        cursor.position() + 3,
        cursor.peek_ahead(3),
        name_links,
        name_failure,
    );
    // The word after the source operand: `exert SOURCE as`, `have SOURCE
    // assign`. Another frame owns `have SOURCE enter ...` or `fight`.
    let after_source = |expected: &str| {
        let mut probe = cursor.clone();
        probe.advance_to(cursor.position() + 3).is_ok()
            && recognize_source_reference(&mut probe, name_links, name_failure).is_ok()
            && word_is(&probe, 0, expected)
    };
    // A word that only might start an unresolved name (`cast historic
    // spells`) is not the source: the source reference must read.
    let source_reads = || {
        let mut probe = cursor.clone();
        probe.advance_to(cursor.position() + 3).is_ok()
            && recognize_source_reference(&mut probe, name_links, name_failure).is_ok()
    };
    match lemma {
        VerbLemma::Cast if source_follows && source_reads() => Some(StaticPermissionKind::SelfCast),
        VerbLemma::Exert if source_follows && after_source("as") => {
            Some(StaticPermissionKind::Exert)
        }
        VerbLemma::Have if source_follows && after_source("assign") => {
            Some(StaticPermissionKind::UnblockedDamage)
        }
        VerbLemma::Choose if peek_is(cursor, 3, "not") => Some(StaticPermissionKind::MayNotUntap),
        VerbLemma::Pay if alternative_mana_cost_follows(cursor) => {
            Some(StaticPermissionKind::AlternativeManaCost)
        }
        VerbLemma::Activate if peek_is(cursor, 3, "abilities") && peek_is(cursor, 4, "of") => {
            Some(StaticPermissionKind::ActivateAsThoughHaste)
        }
        VerbLemma::Activate if activation_allowance_follows(cursor) => {
            Some(StaticPermissionKind::ActivationAllowance)
        }
        _ => None,
    }
}

/// The static permission frame: `you may LEMMA ...`. The action lemma comes
/// from the verb lexicon and selects the action child; the permissions over
/// collections keep their reader (`try_recognize_casting_permission`).
pub(in crate::oracle::canonical) fn try_recognize_static_player_permission(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> CastingPermissionRecognition {
    if let Some((window, width)) = permission_turn_window(cursor) {
        // The window also governs an alternative mana cost (CR 118.9): its
        // uses are counted like a cast allowance's.
        let mut after = cursor.clone();
        if after.advance_to(cursor.position() + width).is_ok()
            && static_permission_kind(&after, name_links, name_failure)
                == Some(StaticPermissionKind::AlternativeManaCost)
        {
            return match try_recognize_static_player_permission(
                &mut after,
                name_links,
                name_failure,
            ) {
                CastingPermissionRecognition::Parsed(
                    PlayerPermissionNode::AlternativeManaCost {
                        cost, spells, one, ..
                    },
                ) => {
                    *cursor = after;
                    CastingPermissionRecognition::Parsed(
                        PlayerPermissionNode::AlternativeManaCost {
                            cost,
                            spells,
                            one,
                            window,
                        },
                    )
                }
                CastingPermissionRecognition::FailedCommitted(failure)
                | CastingPermissionRecognition::RejectedEnvelope(failure) => {
                    CastingPermissionRecognition::FailedCommitted(failure)
                }
                CastingPermissionRecognition::Parsed(_)
                | CastingPermissionRecognition::NotClaimed => {
                    after.enter("permission.window.allowance");
                    CastingPermissionRecognition::FailedCommitted(
                        after.fail("an alternative mana cost governed by the turn window"),
                    )
                }
            };
        }
        return recognize_windowed_permission(cursor, window, width);
    }
    let Some(kind) = static_permission_kind(cursor, name_links, name_failure) else {
        return try_recognize_casting_permission(cursor);
    };
    let child = kind.child();
    let inputs = SourcePermissionInputs {
        name_links,
        name_failure,
    };
    let mut trial = cursor.clone();
    let parsed = (|| -> MachineResult<PlayerPermissionNode> {
        // `SOURCE has flash ...` states the card's own keyword: no actor.
        // The spending allowance reads its own holder (`you` or `players`).
        if !matches!(
            kind,
            StaticPermissionKind::SelfFlash | StaticPermissionKind::SpendManaAsThough
        ) {
            trial.enter("permission.actor");
            trial.consume_phrase(&["you", "may"])?;
        }
        let mut node = child(&mut trial, &inputs)?;
        trial.enter("permission.complete-envelope");
        // The exert child reads its own sentence and reflexive program.
        if !matches!(node, PlayerPermissionNode::ExertAsAttacks { .. }) {
            trial.consume(".")?;
        }
        recognize_off_timing_sacrifice(&mut trial, &mut node)?;
        trial.enter("permission.complete-envelope");
        recognize_permission_reminders(&mut trial, &node)?;
        trial.finish()?;
        Ok(node)
    })();
    match parsed {
        Ok(node) => {
            *cursor = trial;
            CastingPermissionRecognition::Parsed(node)
        }
        Err(failure) => CastingPermissionRecognition::FailedCommitted(failure),
    }
}

/// `activate abilities of PERMANENTS as though THEY had haste` (CR 302.6).
/// The permanents are the shared object collection in the permanent domain;
/// the pronoun of the manner agrees with it (`it`, `they`, `those NOUN`).
fn recognize_haste_activation_permission(
    cursor: &mut OracleTokenCursor<'_>,
    _inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.haste-activation.verb");
    consume_words(cursor, &["activate", "abilities", "of"])?;
    cursor.enter("permission.haste-activation.objects");
    let objects = recognize_object_collection(cursor)?;
    cursor.require(
        objects.denotes_battlefield_permanents(),
        "permanents whose abilities are activated",
    )?;
    cursor.enter("permission.haste-activation.manner");
    consume_words(cursor, &["as", "though"])?;
    if word_is(cursor, 0, "those") {
        consume_word(cursor, "those")?;
        cursor.require(
            cursor.peek().is_some_and(|raw| {
                crate::oracle::characteristic_vocabulary::lookup_permanent_card_type(
                    raw,
                    crate::oracle::characteristic_vocabulary::AcceptedForms::SingularOrPlural,
                )
                .is_some()
                    || raw.eq_ignore_ascii_case("permanents")
            }),
            "the collection's noun after `those`",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    } else {
        cursor.require(
            word_is(cursor, 0, "they") || word_is(cursor, 0, "it"),
            "`they`, `it` or `those NOUN`",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    consume_words(cursor, &["had", "haste"])?;
    Ok(PlayerPermissionNode::ActivateAsThoughHaste { objects })
}

/// `you may activate [the|her|his|its] CLASS abilities`: the head of an
/// activation allowance over a keyword class. Pure lookahead.
fn activation_allowance_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut probe = cursor.clone();
    if probe.advance_to(cursor.position() + 3).is_err() {
        return false;
    }
    if ["the", "her", "his", "its"]
        .iter()
        .any(|determiner| word_is(&probe, 0, determiner))
        && probe.advance_to(probe.position() + 1).is_err()
    {
        return false;
    }
    ability_class_at(&probe)
        .is_some_and(|(class, width)| class.is_some() && word_is(&probe, width, "abilities"))
}

/// `activate [the] CLASS abilities [of PERMANENTS] ALLOWANCE`, `activate
/// her|his|its CLASS abilities ALLOWANCE` or `activate [the] CLASS abilities
/// of SOURCE ALLOWANCE` (CR 602.5d, 606.3). The population is the shared
/// activated-ability population; the source's own abilities are read by the
/// shared source reference. ALLOWANCE is `[on any player's turn] any time
/// you could cast an instant` or `twice each turn rather than only once`.
fn recognize_activation_allowance_permission(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.activation-allowance.verb");
    consume_word(cursor, "activate")?;
    let possessive = ["her", "his", "its"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun));
    if possessive || word_is(cursor, 0, "the") {
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("permission.activation-allowance.abilities");
    // `CLASS abilities of SOURCE`: the source reference must read whole.
    let source_owner = ability_class_at(cursor).is_some_and(|(_, width)| {
        let mut probe = cursor.clone();
        probe.advance_to(cursor.position() + width).is_ok()
            && word_is(&probe, 0, "abilities")
            && word_is(&probe, 1, "of")
            && probe.advance_to(probe.position() + 2).is_ok()
            && recognize_source_reference(&mut probe, inputs.name_links, inputs.name_failure)
                .is_ok()
    });
    let own_source = possessive || source_owner;
    let abilities = if own_source {
        let (class, width) = ability_class_at(cursor)
            .ok_or_else(|| cursor.fail("a keyword class of activated abilities"))?;
        cursor.advance_to(cursor.position() + width)?;
        consume_word(cursor, "abilities")?;
        if source_owner {
            consume_word(cursor, "of")?;
            recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
        }
        ActivatedAbilityPopulationNode {
            class,
            activators: None,
            sources: None,
            sources_named: None,
            target: None,
            excludes_mana_abilities: class.is_some(),
            keyword_cost: false,
        }
    } else {
        recognize_ability_population(cursor, inputs.name_links, inputs.name_failure)?
    };
    cursor.require(
        abilities.class.is_some()
            && abilities.activators.is_none()
            && abilities.target.is_none()
            && !abilities.keyword_cost,
        "a keyword class of the holder's activated abilities, without another activator or a target",
    )?;
    cursor.enter("permission.activation-allowance.allowance");
    let any_turn = word_is(cursor, 0, "on");
    if any_turn {
        consume_words(cursor, &["on", "any", "player's", "turn"])?;
    }
    let allowance = if word_is(cursor, 0, "any") {
        consume_words(
            cursor,
            &["any", "time", "you", "could", "cast", "an", "instant"],
        )?;
        ActivationAllowanceNode::InstantTiming
    } else {
        cursor.require(!any_turn, "instant timing after `on any player's turn`")?;
        consume_words(
            cursor,
            &["twice", "each", "turn", "rather", "than", "only", "once"],
        )?;
        ActivationAllowanceNode::AdditionalUsesEachTurn(1)
    };
    Ok(PlayerPermissionNode::ActivationAllowance {
        abilities,
        own_source,
        allowance,
    })
}

/// `(you | players) may spend MANA as though it were ... [SCOPE]` (CR
/// 609.4b): the holder, the shared allowance, then its scope. SCOPE :=
/// `to cast SPELLS` (the shared spell query of the holder's casts) | `to
/// activate abilities of PERMANENTS` (the shared permanent collection) |
/// nothing (every payment the holder makes).
fn recognize_spend_as_though_permission(
    cursor: &mut OracleTokenCursor<'_>,
    _inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.actor");
    let holder = if peek_is(cursor, 0, "players") {
        cursor.consume_phrase(&["players", "may"])?;
        SpendAllowanceHolder::EachPlayer
    } else {
        cursor.consume_phrase(&["you", "may"])?;
        SpendAllowanceHolder::Controller
    };
    cursor.enter("permission.spending.allowance");
    let allowance = recognize_mana_spend_allowance(cursor)?;
    cursor.enter("permission.spending.scope");
    let scope = if cursor.peek() == Some(".") {
        SpendAllowanceScope::EveryPayment
    } else if peek_is(cursor, 0, "to") && peek_is(cursor, 1, "activate") {
        cursor.consume_phrase(&["to", "activate", "abilities", "of"])?;
        cursor.enter("permission.spending.ability-sources");
        let objects = recognize_object_collection(cursor)?;
        cursor.require(
            objects.denotes_battlefield_permanents(),
            "permanents whose abilities are activated",
        )?;
        SpendAllowanceScope::Activations(objects)
    } else {
        cursor.require(
            peek_is(cursor, 0, "to") && peek_is(cursor, 1, "cast"),
            "a scope `to cast SPELLS` or `to activate abilities of PERMANENTS`, or none",
        )?;
        cursor.consume_phrase(&["to", "cast"])?;
        let spells = recognize_spell_cast_collection(cursor)?;
        cursor.enter("permission.spending.spells");
        cursor.require(
            matches!(
                spells.caster,
                None | Some(SpellCasterScope::AbilityController)
            ) && !object_predicate_uses_x(&spells.predicate),
            "spells the holder casts, without another caster or an undeclared numeric producer",
        )?;
        SpendAllowanceScope::Spells(spells.predicate)
    };
    Ok(PlayerPermissionNode::SpendManaAsThough {
        holder,
        allowance,
        scope,
    })
}

/// `from [your] graveyard` / `from exile`: a zone the card's own casting
/// permission functions from.
fn recognize_self_cast_origin(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CardZoneName> {
    cursor.enter("permission.self-cast.origin");
    cursor.consume("from")?;
    if peek_is(cursor, 0, "your") {
        cursor.consume("your")?;
    }
    let zone = recognize_card_zone_atom(cursor)?;
    cursor.require(
        matches!(zone, CardZoneName::Graveyard | CardZoneName::Exile),
        "a zone the card's own permission functions from: a graveyard or exile",
    )?;
    Ok(zone)
}

/// `you may cast SOURCE [from ZONE [or from ZONE]] [as though it had flash]
/// [CONDITION]`.
fn recognize_self_cast_permission(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.self-cast.verb");
    cursor.consume("cast")?;
    cursor.enter("permission.self-cast.source");
    recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
    let mut origin = None;
    let mut alternative_origin = None;
    if peek_is(cursor, 0, "from") {
        origin = Some(recognize_self_cast_origin(cursor)?);
        if peek_is(cursor, 0, "or") && peek_is(cursor, 1, "from") {
            // `from your graveyard or from exile` (CR 113.6).
            cursor.consume("or")?;
            alternative_origin = Some(recognize_self_cast_origin(cursor)?);
        }
        cursor.enter("permission.self-cast.origin-list");
        cursor.require(
            alternative_origin != origin && !peek_is(cursor, 0, "or") && !peek_is(cursor, 0, ","),
            "one origin zone, or a graveyard and exile",
        )?;
    }
    let as_though_flash = peek_is(cursor, 0, "as") && peek_is(cursor, 1, "though");
    if as_though_flash {
        cursor.enter("permission.self-cast.manner");
        consume_words(cursor, &["as", "though", "it", "had", "flash"])?;
    }
    let mut timing_cost = None;
    if as_though_flash
        && origin.is_none()
        && peek_is(cursor, 0, "if")
        && peek_is(cursor, 1, "you")
        && peek_is(cursor, 2, "pay")
    {
        cursor.enter("permission.self-cast.timing-cost");
        consume_words(cursor, &["if", "you", "pay"])?;
        let cost = recognize_mana_cost(cursor)?;
        cost.fixed_runtime_mana_value()
            .map_err(|error| cursor.fail(error.expected()))?;
        consume_words(cursor, &["more", "to", "cast", "it"])?;
        timing_cost = Some(cost);
    }
    // `using its KEYWORD ability`: the registered casting keyword whose
    // alternative cost every cast through this permission uses.
    let mut using_keyword = None;
    if origin.is_some() && peek_is(cursor, 0, "using") && peek_is(cursor, 1, "its") {
        cursor.enter("permission.self-cast.using-keyword");
        consume_words(cursor, &["using", "its"])?;
        let (keyword, width) = cursor.require_value(
            super::casting_keyword_named_at(cursor),
            "a registered casting keyword after `using its`",
        )?;
        let start = cursor.position();
        cursor.advance_to(start + width)?;
        consume_words(cursor, &["ability"])?;
        using_keyword = Some(keyword);
    }
    cursor.enter("permission.self-cast.cost");
    cursor.require(
        !peek_is(cursor, 0, "by")
            && !peek_is(cursor, 0, "using")
            && !(peek_is(cursor, 0, "if")
                && peek_is(cursor, 1, "you")
                && peek_is(cursor, 2, "pay")),
        "a self casting permission without its own alternative or additional cost",
    )?;
    cursor.require(
        origin.is_some() || as_though_flash,
        "a source zone or a timing manner for the card's own permission",
    )?;
    let condition = if timing_cost.is_some() {
        None
    } else {
        recognize_permission_condition(cursor, inputs)?
    };
    Ok(PlayerPermissionNode::CastSelf(SelfCastPermissionNode {
        origin,
        alternative_origin,
        as_though_flash,
        timing_cost,
        condition,
        using_keyword,
        off_timing_sacrifice: false,
    }))
}

/// The consequence sentence of a card's own flash permission, after its full
/// stop: `If you cast it any time a sorcery couldn't have been cast, the
/// controller of the permanent it becomes sacrifices it at the beginning of
/// the next cleanup step.` It is about the spell the permission casts, so
/// only that permission owns it.
fn recognize_off_timing_sacrifice(
    cursor: &mut OracleTokenCursor<'_>,
    node: &mut PlayerPermissionNode,
) -> MachineResult<()> {
    let PlayerPermissionNode::CastSelf(permission) = node else {
        return Ok(());
    };
    if !permission.as_though_flash
        || !["if", "you", "cast", "it", "any", "time"]
            .iter()
            .enumerate()
            .all(|(offset, word)| peek_is(cursor, offset, word))
    {
        return Ok(());
    }
    cursor.enter("permission.self-cast.off-timing.cast");
    consume_words(
        cursor,
        &["if", "you", "cast", "it", "any", "time", "a", "sorcery"],
    )?;
    cursor.require(
        super::contraction_is(cursor, 0, "couldn", "t"),
        "`couldn't have been cast`",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    consume_words(cursor, &["have", "been", "cast"])?;
    cursor.consume(",")?;
    cursor.enter("permission.self-cast.off-timing.sacrifice");
    consume_words(
        cursor,
        &[
            "the",
            "controller",
            "of",
            "the",
            "permanent",
            "it",
            "becomes",
            "sacrifices",
            "it",
        ],
    )?;
    cursor.enter("permission.self-cast.off-timing.step");
    consume_words(
        cursor,
        &[
            "at",
            "the",
            "beginning",
            "of",
            "the",
            "next",
            "cleanup",
            "step",
        ],
    )?;
    cursor.consume(".")?;
    permission.off_timing_sacrifice = true;
    Ok(())
}

/// `SOURCE has flash as long as|if ...` at the cursor: the source operand
/// reads, then `has flash` and a condition introducer follow. Lexical
/// lookahead after the shared source reference; it commits nothing.
fn self_flash_statement_starts(
    cursor: &OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> bool {
    if !source_reference_starts_at(cursor.position(), cursor.peek(), name_links, name_failure) {
        return false;
    }
    let mut probe = cursor.clone();
    recognize_source_reference(&mut probe, name_links, name_failure).is_ok()
        && word_is(&probe, 0, "has")
        && word_is(&probe, 1, "flash")
        && (word_is(&probe, 2, "if") || (word_is(&probe, 2, "as") && word_is(&probe, 3, "long")))
}

/// `SOURCE has flash as long as|if CONDITION` (CR 702.8a, 611.3a): while
/// the condition holds the card may be cast any time its controller could
/// cast an instant. It is the card's own timing permission, read and lowered
/// exactly as `you may cast SOURCE as though it had flash CONDITION`; the
/// condition is the shared static condition and is required (an
/// unconditional `has flash` is the printed keyword, not this statement).
fn recognize_self_flash_statement(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.self-flash.source");
    recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
    cursor.enter("permission.self-flash.keyword");
    consume_words(cursor, &["has", "flash"])?;
    cursor.enter("permission.self-flash.condition");
    let condition = recognize_permission_condition(cursor, inputs)?;
    let condition = cursor.require_value(
        condition,
        "`as long as CONDITION` or `if CONDITION` gating the card's own flash",
    )?;
    Ok(PlayerPermissionNode::CastSelf(SelfCastPermissionNode {
        origin: None,
        alternative_origin: None,
        as_though_flash: true,
        timing_cost: None,
        condition: Some(condition),
        using_keyword: None,
        off_timing_sacrifice: false,
    }))
}

/// `if CONDITION` / `as long as CONDITION` after the permission: the shared
/// static condition program (CR 611.3a). The sentence end stays with the
/// envelope.
fn recognize_permission_condition(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<Option<ConditionNode>> {
    let width = if peek_is(cursor, 0, "if") {
        1
    } else if peek_is(cursor, 0, "as") && peek_is(cursor, 1, "long") && peek_is(cursor, 2, "as") {
        3
    } else {
        return Ok(None);
    };
    cursor.enter("permission.condition.introducer");
    cursor.advance_to(cursor.position() + width)?;
    recognize_static_condition(
        cursor,
        StaticConditionContext {
            source_subject: false,
            name_links: inputs.name_links,
            name_failure: inputs.name_failure,
        },
    )
    .map(Some)
}

/// The pronoun resuming a source creature (`it`, `he`, `she`).
fn source_pronoun(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<&'static str> {
    ["it", "he", "she"]
        .into_iter()
        .find(|pronoun| word_is(cursor, offset, pronoun))
}

/// `exert SOURCE as PRONOUN attacks. [When you do, PROGRAM.]`. The
/// reflexive program reads the exerted creature as its `it` (CR 603.12).
fn recognize_exert_permission(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.exert.verb");
    cursor.consume("exert")?;
    cursor.enter("permission.exert.source");
    recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
    cursor.enter("permission.exert.timing");
    cursor.consume("as")?;
    let pronoun = source_pronoun(cursor, 0)
        .ok_or_else(|| cursor.fail("the source pronoun of the attack declaration"))?;
    consume_words(cursor, &[pronoun, "attacks", "."])?;
    if !(peek_is(cursor, 0, "when") && peek_is(cursor, 1, "you") && peek_is(cursor, 2, "do")) {
        return Ok(PlayerPermissionNode::ExertAsAttacks { reflexive: None });
    }
    cursor.enter("permission.exert.reflexive-connector");
    consume_words(cursor, &["when", "you", "do", ","])?;
    cursor.enter("permission.exert.reflexive-body");
    let end = root_reminder_start(cursor);
    let context = triggered_body_context(
        EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf)
            .with_source_event_subject(LocalObjectReference::SourceSelf),
        None,
    );
    let program = cursor.bounded(end, |body| {
        recognize_effect_program_with_context(
            body,
            inputs.name_links,
            inputs.name_failure,
            &context,
        )
    })?;
    Ok(PlayerPermissionNode::ExertAsAttacks {
        reflexive: Some(program),
    })
}

/// The absolute position of the first root parenthetical, or the end.
fn root_reminder_start(cursor: &OracleTokenCursor<'_>) -> usize {
    let mut quoted = false;
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        match raw {
            "\"" => quoted = !quoted,
            "(" if !quoted => return cursor.position() + offset,
            _ => {}
        }
        offset += 1;
    }
    cursor.position() + offset
}

/// `have SOURCE assign POSSESSIVE combat damage as though PRONOUN weren't
/// blocked`.
fn recognize_unblocked_damage_permission(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.unblocked-damage.verb");
    cursor.consume("have")?;
    cursor.enter("permission.unblocked-damage.source");
    recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
    cursor.enter("permission.unblocked-damage.action");
    consume_word(cursor, "assign")?;
    let possessive = ["its", "his", "her"]
        .into_iter()
        .find(|word| word_is(cursor, 0, word))
        .ok_or_else(|| cursor.fail("the source's possessive before `combat damage`"))?;
    consume_words(cursor, &[possessive, "combat", "damage"])?;
    cursor.enter("permission.unblocked-damage.manner");
    consume_words(cursor, &["as", "though"])?;
    let pronoun = source_pronoun(cursor, 0)
        .ok_or_else(|| cursor.fail("the source pronoun of the damage manner"))?;
    consume_words(cursor, &[pronoun, "weren't", "blocked"])?;
    Ok(PlayerPermissionNode::AssignCombatDamageAsThoughUnblocked)
}

/// `choose not to untap SOURCE during your untap step`.
fn recognize_may_not_untap_permission(
    cursor: &mut OracleTokenCursor<'_>,
    inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.untap-choice.verb");
    consume_words(cursor, &["choose", "not", "to", "untap"])?;
    cursor.enter("permission.untap-choice.source");
    recognize_source_reference(cursor, inputs.name_links, inputs.name_failure)?;
    cursor.enter("permission.untap-choice.step");
    consume_words(cursor, &["during", "your", "untap", "step"])?;
    Ok(PlayerPermissionNode::MayChooseNotToUntap)
}

/// `pay MANA rather than pay the mana cost for ...` in this sentence.
fn alternative_mana_cost_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 3;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "." | "(") {
            return false;
        }
        if ["rather", "than", "pay", "the", "mana", "cost", "for"]
            .iter()
            .enumerate()
            .all(|(at, word)| peek_is(cursor, offset + at, word))
        {
            return true;
        }
        offset += 1;
    }
    false
}

/// `pay MANA rather than pay the mana cost for SPELLS you cast`: the shared
/// mana-cost reader and the shared spell query; the caster relation must be
/// the permission actor.
fn recognize_alternative_mana_cost_permission(
    cursor: &mut OracleTokenCursor<'_>,
    _inputs: &SourcePermissionInputs<'_>,
) -> MachineResult<PlayerPermissionNode> {
    cursor.enter("permission.alternative-cost.verb");
    cursor.consume("pay")?;
    cursor.enter("permission.alternative-cost.mana");
    let cost = recognize_mana_cost(cursor)?;
    cost.fixed_runtime_mana_value()
        .map_err(|error| cursor.fail(error.expected()))?;
    cursor.enter("permission.alternative-cost.replaced");
    consume_words(
        cursor,
        &["rather", "than", "pay", "the", "mana", "cost", "for"],
    )?;
    cursor.enter("permission.alternative-cost.spells");
    // `a colorless spell you cast`: one spell for each use of the permission.
    let one = word_is(cursor, 0, "a") || word_is(cursor, 0, "an");
    if one {
        cursor.advance_to(cursor.position() + 1)?;
    }
    let spells = recognize_spell_cast_collection_with_origin(cursor)?;
    cursor.require(
        spells.caster == Some(SpellCasterScope::AbilityController)
            && !object_predicate_uses_x(&spells.predicate),
        "spells the permission actor casts, without an undeclared numeric producer",
    )?;
    Ok(PlayerPermissionNode::AlternativeManaCost {
        cost,
        spells: spells.predicate,
        one,
        window: PermissionTurnWindowNode::Always,
    })
}

/// `once during each of your turns ,` / `once each turn ,` / `during each
/// of your turns ,`: the turn window before the actor, and its width with
/// the comma.
fn permission_turn_window(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(PermissionTurnWindowNode, usize)> {
    let during = |offset: usize| {
        ["during", "each", "of", "your", "turns", ","]
            .iter()
            .enumerate()
            .all(|(at, word)| peek_is(cursor, offset + at, word))
    };
    if peek_is(cursor, 0, "once") && during(1) {
        Some((PermissionTurnWindowNode::OnceDuringYourTurns, 7))
    } else if ["once", "each", "turn", ","]
        .iter()
        .enumerate()
        .all(|(at, word)| peek_is(cursor, at, word))
    {
        Some((PermissionTurnWindowNode::OnceEachTurn, 4))
    } else if during(0) {
        Some((PermissionTurnWindowNode::DuringYourTurns, 6))
    } else if ["during", "your", "turn", ",", "you", "may"]
        .iter()
        .enumerate()
        .all(|(at, word)| peek_is(cursor, at, word))
        && linked_exile_cast_follows(cursor, 6)
    {
        // `During your turn, you may cast cards exiled with SOURCE`: the
        // same window; other clauses keep the readers they have.
        Some((PermissionTurnWindowNode::DuringYourTurns, 4))
    } else {
        None
    }
}

/// `cast|play [SPELLS from among] cards [you own] exiled with` at `offset`,
/// within the sentence. Lexical lookahead only.
fn linked_exile_cast_follows(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    (peek_is(cursor, offset, "cast") || peek_is(cursor, offset, "play"))
        && (offset + 1..offset + 14)
            .take_while(|at| cursor.peek_ahead(*at).is_some_and(|raw| raw != "."))
            .any(|at| linked_exile_card_set_starts(cursor, at))
}

/// A turn window governs the collection allowance after it. The window
/// commits the frame: the allowance's own failure, or its absence, is this
/// frame's failure.
fn recognize_windowed_permission(
    cursor: &mut OracleTokenCursor<'_>,
    window: PermissionTurnWindowNode,
    width: usize,
) -> CastingPermissionRecognition {
    let mut trial = cursor.clone();
    trial.enter("permission.window");
    if let Err(failure) = trial.advance_to(trial.position() + width) {
        return CastingPermissionRecognition::FailedCommitted(failure);
    }
    match try_recognize_casting_permission(&mut trial) {
        CastingPermissionRecognition::Parsed(PlayerPermissionNode::Act(mut node)) => {
            node.window = window;
            *cursor = trial;
            CastingPermissionRecognition::Parsed(PlayerPermissionNode::Act(node))
        }
        CastingPermissionRecognition::Parsed(_) => {
            trial.enter("permission.window.allowance");
            CastingPermissionRecognition::FailedCommitted(
                trial.fail("a cast or play allowance governed by the turn window"),
            )
        }
        CastingPermissionRecognition::FailedCommitted(failure)
        | CastingPermissionRecognition::RejectedEnvelope(failure) => {
            CastingPermissionRecognition::FailedCommitted(failure)
        }
        CastingPermissionRecognition::NotClaimed => {
            trial.enter("permission.window.allowance");
            CastingPermissionRecognition::FailedCommitted(
                trial.fail("a cast or play allowance governed by the turn window"),
            )
        }
    }
}
