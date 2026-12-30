//! `EFFECT unless PAYER COST` (CR 118.12) and `EFFECT unless CONDITION`.
//!
//! ```text
//! UnlessClause := "unless" (Payer CostSequence | Condition)
//! Payer        := "you" | "they" | PERFORMER | INDEFINITE-PLAYER
//!               | "each" (`player` | `opponent`) (refused)
//! INDEFINITE-PLAYER := ("a" | "any") "player" | ("an" | "any") "opponent"
//! PERFORMER    := the shared performer subject (`its controller`, `that
//!                 NOUN's controller`, `that player`, ...), bound by the
//!                 guarded actions or by the triggering event
//! Payment      := CostSequence ("or" CostSequence)*
//! CostSequence := payment actions conjugated for the payer, joined by "and"
//! Condition    := Boolean list of the one condition language's atoms
//! ```
//!
//! `they` / `that player` name the one player the guarded clause names: a
//! declared player, the performer, the player in the guarded action's own
//! player slot (the player who loses life, discards, sacrifices or is dealt
//! the damage), each member of a quantified subject, or the triggering
//! event's player when the clause names no other player. Alternative
//! payments (`unless they sacrifice a permanent or discard a card`) let the
//! payer choose one of them (CR 118.12); paying none leaves the actions.
//!
//! The sequence parent owns the frame: the guarded actions (those of the
//! sentence after its last `then`), the sentence end and the scope of a
//! following `where X`. This child reads only the clause. The payer is a
//! shared player reference bound by the guarded actions, never guessed. The
//! cost is the shared `CostSequenceNode` of ordinary payment actions projected
//! onto the resolution `CostProgram`; the parent lowering adds the `unless`
//! semantics (the payer chooses; an unpayable cost counts as not paid).
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::ActingSubject;
use super::{
    BoundPlayerReference, ConditionContext, ConditionNode, ConditionScope, CostListGrammar,
    CostSequenceNode, DamageRecipientNode, LocalEffectNode, LocalPlayerReference,
    ObjectPlayerRelation, ObjectSubjectAntecedent, PaymentActionNode, PaymentObjectFilter,
    PaymentObjectsNode, PerformerContext, PerformerNode, PermanentEffectReference, PlayerBinding,
    PlayerEffectSubject, PlayerPopulation, PlayerQuantifier, PlayerTargetBinding,
    ResolutionCostNode, TargetBinding, TargetListNode, TargetSelector, TypedObservedEventObject,
    conjugated_payment_action_starts, extend_scaled_mana_payment,
    object_related_player_head_length, project_resolution_cost_sequence, quantified_player_head,
    recognize_boolean_condition_list_before_separator, recognize_condition_atom,
    recognize_conjugated_cost_sequence, recognize_gapped_alternative_payment, recognize_performer,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The player who may pay. Each variant is a binding the guarded actions
/// proved; the lowering resolves it to a game player at resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum UnlessPayerNode {
    /// `you`: the ability's controller.
    Controller,
    /// `its controller`: the controller of the guarded action's target.
    ControllerOf(TargetBinding),
    /// `that player`: the player target declared by the guarded actions.
    BoundPlayer(PlayerTargetBinding),
    /// `they`: each player of the guarded quantified subject (`each player
    /// loses 2 life unless they ...`). The frame distributes over that
    /// population; each player pays or suffers the action (CR 101.4).
    QuantifiedPlayer,
    /// `they`: the one player who performs the guarded action (`that
    /// source's controller loses that much life unless they sacrifice ...`,
    /// `its controller sacrifices a permanent unless they pay {1}`). The
    /// lowering reads the performer the guarded steps share.
    Performer,
    /// `they` / `that player`: the one player the guarded action's own
    /// player slot names (`that player loses 5 life unless they discard a
    /// card`, `this enchantment deals 2 damage to that player unless they
    /// pay {2}`). The lowering reads the player every guarded primitive acts
    /// on and refuses steps that disagree.
    ActingPlayer,
    /// A player the binding environment names without the guarded actions
    /// declaring it: the triggering event's player (`Whenever a player casts
    /// a spell, counter it unless that player pays {3}`) or the controller of
    /// the event's object or of the permanent the source is attached to
    /// (`destroy that creature unless its controller pays {2}`).
    Bound(BoundPlayerReference),
    /// `its controller` after a guarded counter of the stack object the
    /// triggering event records (`Whenever this creature becomes the target
    /// of a spell or ability an opponent controls, counter that spell or
    /// ability unless its controller pays {2}`, CR 110.2, 603.2): the
    /// controller of that event stack object.
    EventStackObjectController,
    /// `any player`, `an opponent`: any one member of the population may pay
    /// (CR 118.12). Each is asked in APNAP order (CR 101.4) until one pays;
    /// the guarded actions happen when nobody does.
    AnyOf(PlayerPopulation),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum UnlessClauseNode {
    /// The guarded actions happen unless the payer pays the whole cost, or
    /// the whole of one of the `alternatives` the payer chooses instead.
    Payment {
        payer: UnlessPayerNode,
        cost: ResolutionCostNode,
        /// `or COST` payments the payer may choose instead (CR 118.12), in
        /// written order. Empty for one payment.
        alternatives: Vec<ResolutionCostNode>,
    },
    /// The guarded actions happen unless the condition holds at resolution.
    Condition(ConditionNode),
    /// `unless PAYER has SOURCE deal N damage to them` (CR 118.12): the
    /// payer may choose to have the ability's own source deal `amount`
    /// damage to them; the guarded actions happen unless that damage
    /// instruction is actually performed. It is no cost of the resolution
    /// cost program: the lowering offers the instruction to the payer as
    /// their own (`offerAction`) and runs the guarded actions when it is
    /// declined or not performed.
    CausedDamage {
        payer: UnlessPayerNode,
        amount: super::NumericExpression,
    },
}

/// One `unless` frame over the actions `first_effect..end_effect` of the
/// enclosing sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct UnlessFrameNode {
    pub first_effect: usize,
    pub end_effect: usize,
    pub clause: UnlessClauseNode,
}

impl UnlessFrameNode {
    /// The same frame over a sequence whose actions are shifted by `offset`.
    pub(in crate::oracle::canonical) fn shifted(self, offset: usize) -> Self {
        let shift_target = |binding: TargetBinding| TargetBinding {
            effect_index: binding.effect_index + offset,
            ..binding
        };
        let shift_payer = |payer: UnlessPayerNode| match payer {
            UnlessPayerNode::Controller => UnlessPayerNode::Controller,
            UnlessPayerNode::ControllerOf(binding) => {
                UnlessPayerNode::ControllerOf(shift_target(binding))
            }
            UnlessPayerNode::BoundPlayer(binding) => {
                UnlessPayerNode::BoundPlayer(PlayerTargetBinding {
                    effect_index: binding.effect_index + offset,
                })
            }
            UnlessPayerNode::QuantifiedPlayer => UnlessPayerNode::QuantifiedPlayer,
            UnlessPayerNode::AnyOf(population) => UnlessPayerNode::AnyOf(population),
            UnlessPayerNode::Performer => UnlessPayerNode::Performer,
            UnlessPayerNode::ActingPlayer => UnlessPayerNode::ActingPlayer,
            UnlessPayerNode::Bound(reference) => {
                UnlessPayerNode::Bound(shift_bound_player(reference, offset))
            }
            UnlessPayerNode::EventStackObjectController => {
                UnlessPayerNode::EventStackObjectController
            }
        };
        let clause = match self.clause {
            UnlessClauseNode::Payment {
                payer,
                cost,
                alternatives,
            } => UnlessClauseNode::Payment {
                payer: shift_payer(payer),
                cost,
                alternatives,
            },
            UnlessClauseNode::CausedDamage { payer, amount } => UnlessClauseNode::CausedDamage {
                payer: shift_payer(payer),
                amount,
            },
            condition @ UnlessClauseNode::Condition(_) => condition,
        };
        Self {
            first_effect: self.first_effect + offset,
            end_effect: self.end_effect + offset,
            clause,
        }
    }
}

/// A player reference whose program bindings move with the sequence.
fn shift_bound_player(reference: BoundPlayerReference, offset: usize) -> BoundPlayerReference {
    let shift_object = |object: PermanentEffectReference| match object {
        PermanentEffectReference::Target(binding) => {
            PermanentEffectReference::Target(TargetBinding {
                effect_index: binding.effect_index + offset,
                ..binding
            })
        }
        other => other,
    };
    match reference {
        BoundPlayerReference::Bound(PlayerBinding(index)) => {
            BoundPlayerReference::Bound(PlayerBinding(index + offset))
        }
        BoundPlayerReference::ObjectRelation { relation, object } => {
            BoundPlayerReference::ObjectRelation {
                relation,
                object: shift_object(object),
            }
        }
        other => other,
    }
}

/// What the guarded actions of an `unless` frame name, as the sequence
/// parent proved it: the antecedents a payer may name (CR 118.12).
#[derive(Clone, Debug, Default)]
pub(in crate::oracle::canonical) struct UnlessGuardedActions {
    /// The singular object target the guarded actions declared.
    pub target: Option<TargetBinding>,
    /// The selector that declared `target`, whose nominals a possessive
    /// payer names (`that creature's controller`).
    pub target_selector: Option<TargetSelector>,
    /// The player target the guarded actions declared.
    pub player: Option<PlayerTargetBinding>,
    /// The guarded action is one quantified player action whose population
    /// `they` names.
    pub quantified_subject: bool,
    /// The guarded action is one action performed by a single player other
    /// than the controller.
    pub performed_subject: bool,
    /// The guarded action is one action whose own player slot names one
    /// player other than the controller (the player who loses life, draws,
    /// discards, sacrifices, or is dealt the damage).
    pub acting_player: bool,
    /// The triggering event records exactly one player (CR 603.2).
    pub event_player: bool,
    /// The singular object of the guarded clause that is no declared target
    /// (the event's object, the permanent the source is attached to): the
    /// antecedent of `its controller` / `that creature's controller`.
    pub event_object: Option<ObjectSubjectAntecedent>,
    /// The one spell the guarded counter declared: `they` names its
    /// controller, the clause's only player (`counter target spell an
    /// opponent controls unless they pay {1}`).
    pub countered_spell: Option<TargetBinding>,
    /// The last guarded action counters the stack object the triggering
    /// event records, which `its` then names (`counter that spell or
    /// ability unless its controller pays {2}`).
    pub event_stack_object: bool,
    /// The guarded actions are the body of a `For each PLAYER, ...` frame
    /// (`for each opponent, you create a token unless that player
    /// sacrifices a creature`, CR 608.2c): `that player` / `they` without a
    /// nearer declared or acting player names the member of the pass, which
    /// the loop binds (`program_iteration_lowering::lower_player_iteration`).
    pub iterated_player: bool,
    /// The triggering event names the ability's own source as its subject and
    /// no guarded action offers another object: a pronoun of the condition
    /// denotes that source (`When Katara enters, ... discard a card unless
    /// her additional cost was paid`, CR 603.2, 608.2c).
    pub event_source: bool,
}

/// True when the action's own player slot names one player other than the
/// controller: the player who loses or gains life, performs a player action,
/// or is dealt the damage. That player is the antecedent of an `unless`
/// payer `they` / `that player`; the lowering reads the slot itself.
///
/// A slot bound to an earlier declaration (`its controller`, `that player`)
/// names one player only when that declaration's slot holds at most one
/// object or player (CR 118.12: one player chooses to pay); `effects` is the
/// program the bindings index.
pub(in crate::oracle::canonical) fn names_one_acting_player(
    effect: &LocalEffectNode,
    effects: &[LocalEffectNode],
) -> bool {
    // A declared target names one payer only when its one slot can hold a
    // single player (`target player`, not `any number of target players`
    // or `any target`): CR 118.12 has one player choose to pay.
    let one_player_slot = |targets: &TargetListNode| {
        matches!(
            targets.slots.as_slice(),
            [slot] if slot.cardinality.maximum == 1
                && slot.count.is_none()
                && matches!(slot.selector, TargetSelector::Player(_))
        )
    };
    // The declared slot an object binding names holds at most one object.
    let singular_object_slot = |binding: TargetBinding| {
        effects
            .get(binding.effect_index)
            .and_then(super::permanent_subject::declared_target_list)
            .and_then(|targets| targets.slots.get(binding.slot_index))
            .is_none_or(|slot| slot.cardinality.maximum == 1 && slot.count.is_none())
    };
    // The declaration an earlier player binding names holds one player.
    let singular_player_binding = |binding: PlayerBinding| match effects.get(binding.0) {
        Some(LocalEffectNode::PlayerAction(action)) => match &action.player {
            PlayerEffectSubject::DeclaredTarget { target, .. } => one_player_slot(target),
            _ => true,
        },
        Some(LocalEffectNode::DealDamage(damage)) => match &damage.recipient {
            DamageRecipientNode::Targets(targets) => {
                targets.slots.len() == 1
                    && targets.slots[0].cardinality.maximum == 1
                    && targets.slots[0].count.is_none()
            }
            _ => true,
        },
        Some(LocalEffectNode::Choose(choice)) => choice.declared_targets().is_none_or(|targets| {
            targets.slots.len() == 1
                && targets.slots[0].cardinality.maximum == 1
                && targets.slots[0].count.is_none()
        }),
        _ => true,
    };
    let single_object_relation = |object: &PermanentEffectReference| match object {
        PermanentEffectReference::TargetSet(_) => false,
        PermanentEffectReference::Target(binding) => singular_object_slot(*binding),
        _ => true,
    };
    let single_player = |player: &LocalPlayerReference| match player {
        LocalPlayerReference::Controller => false,
        LocalPlayerReference::ControllerOf(binding) => singular_object_slot(*binding),
        LocalPlayerReference::ControllerOfQualified(reference) => {
            singular_object_slot(reference.binding)
        }
        LocalPlayerReference::Bound(reference) => match reference {
            BoundPlayerReference::DefendingPlayer | BoundPlayerReference::ActingPlayer => false,
            BoundPlayerReference::Bound(binding) => singular_player_binding(*binding),
            BoundPlayerReference::ObjectRelation { object, .. } => single_object_relation(object),
            _ => true,
        },
    };
    match effect {
        LocalEffectNode::PlayerAction(action) => match &action.player {
            PlayerEffectSubject::Controller => false,
            PlayerEffectSubject::DeclaredTarget { target, .. } => one_player_slot(target),
            PlayerEffectSubject::ObjectRelation { object, .. } => single_object_relation(object),
            PlayerEffectSubject::Bound(binding) => singular_player_binding(*binding),
            PlayerEffectSubject::EventPlayer => true,
        },
        LocalEffectNode::LoseLife(life) => single_player(&life.player),
        LocalEffectNode::TargetPlayerLife(_) => true,
        LocalEffectNode::DealDamage(damage) => match &damage.recipient {
            DamageRecipientNode::Player(player) => single_player(player),
            DamageRecipientNode::BoundPlayer(reference) => {
                single_player(&LocalPlayerReference::Bound(*reference))
            }
            DamageRecipientNode::Targets(targets) => one_player_slot(targets),
            _ => false,
        },
        _ => false,
    }
}

/// Reads `unless PAYER COST` or `unless CONDITION`, stopping before the
/// sentence end owned by the parent. `target` and `player` are the singular
/// object and player bindings the guarded actions declared, if any;
/// `quantified_subject` is true when the guarded action is one quantified
/// player action whose population `they` names; `performed_subject` is true
/// when the guarded action is one action performed by a single player other
/// than the controller, whom `they` names.
pub(in crate::oracle::canonical) fn recognize_unless_clause(
    cursor: &mut OracleTokenCursor<'_>,
    target: Option<TargetBinding>,
    player: Option<PlayerTargetBinding>,
    quantified_subject: bool,
    performed_subject: bool,
) -> MachineResult<UnlessClauseNode> {
    recognize_guarded_unless_clause(
        cursor,
        &UnlessGuardedActions {
            target,
            player,
            quantified_subject,
            performed_subject,
            ..UnlessGuardedActions::default()
        },
    )
}

/// [`recognize_unless_clause`] over every antecedent the guarded actions
/// proved (`UnlessGuardedActions`).
pub(in crate::oracle::canonical) fn recognize_guarded_unless_clause(
    cursor: &mut OracleTokenCursor<'_>,
    guarded: &UnlessGuardedActions,
) -> MachineResult<UnlessClauseNode> {
    recognize_named_unless_clause(cursor, guarded, &[], None)
}

/// [`recognize_guarded_unless_clause`] with the card's name links, which a
/// caused-damage payment reads to name the ability's source (`unless its
/// controller has Lava Blister deal 6 damage to them`).
pub(in crate::oracle::canonical) fn recognize_named_unless_clause(
    cursor: &mut OracleTokenCursor<'_>,
    guarded: &UnlessGuardedActions,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<UnlessClauseNode> {
    let player = guarded.player;
    let quantified_subject = guarded.quantified_subject;
    let performed_subject = guarded.performed_subject;
    cursor.enter("sequence.unless.introducer");
    cursor.consume("unless")?;
    cursor.enter("sequence.unless.payer");
    let word = |cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    // `you` pays only when a payment action conjugated for it follows; any
    // other clause is a state condition of the one condition language.
    let payment_starts = |trial: &OracleTokenCursor<'_>, form: ActingSubject| {
        conjugated_payment_action_starts(trial, form) || caused_damage_payment_starts(trial, form)
    };
    let you_pay = word(cursor, 0, "you") && {
        let mut trial = cursor.clone();
        trial.consume("you").is_ok() && payment_starts(&trial, ActingSubject::CONTROLLER)
    };
    // `that NOUN's controller` (S3's shared performer head) pays only when
    // a payment action conjugated for it follows, like `you`.
    let related_payer = object_related_player_head_length(cursor).is_some_and(|length| {
        let mut trial = cursor.clone();
        trial.advance_to(trial.position() + length).is_ok()
            && payment_starts(&trial, ActingSubject::THIRD_SINGULAR)
    });
    // A quantified player of the shared player grammar (`an opponent`, `a
    // player`, `any player`, `each opponent`) followed by a payment
    // conjugated for it is a payer clause too, never a state condition.
    let quantified_payer = quantified_player_head(cursor)
        .filter(|(quantifier, _)| *quantifier != PlayerQuantifier::None)
        .filter(|_| {
            let mut trial = cursor.clone();
            trial.advance_to(trial.position() + 2).is_ok()
                && conjugated_payment_action_starts(&trial, ActingSubject::THIRD_SINGULAR)
        });
    let payer_starts = you_pay
        || quantified_payer.is_some()
        || related_payer
        || (word(cursor, 0, "its") && word(cursor, 1, "controller"))
        || (word(cursor, 0, "that") && word(cursor, 1, "player"))
        || word(cursor, 0, "they");
    let (payer, form) = if !payer_starts {
        cursor.enter("sequence.unless.condition");
        let context = ConditionContext::standalone(
            ConditionScope::Unless,
            name_links,
            name_failure,
            guarded.event_source,
        );
        let condition = recognize_boolean_condition_list_before_separator(cursor, |cursor| {
            recognize_condition_atom(cursor, &context)
        })?;
        return Ok(UnlessClauseNode::Condition(condition));
    } else if word(cursor, 0, "you") {
        cursor.consume("you")?;
        (UnlessPayerNode::Controller, ActingSubject::CONTROLLER)
    } else if word(cursor, 0, "its")
        && word(cursor, 1, "controller")
        && guarded.target.is_none()
        && guarded.event_stack_object
    {
        // The guarded counter's object is the event's stack object; no
        // declared object competes for `its` (CR 608.2c).
        cursor.enter("sequence.unless.payer.event-stack-controller");
        cursor.consume_phrase(&["its", "controller"])?;
        (
            UnlessPayerNode::EventStackObjectController,
            ActingSubject::THIRD_SINGULAR,
        )
    } else if word(cursor, 0, "that") && word(cursor, 1, "player") && player.is_some() {
        cursor.enter("sequence.unless.payer.bound-player");
        (
            recognize_performed_payer(cursor, guarded)?,
            ActingSubject::THIRD_SINGULAR,
        )
    } else if word(cursor, 0, "that") && word(cursor, 1, "player") {
        // `that player` names the one player of the guarded clause: each
        // member of its quantified subject, the player its own player slot
        // names, or the triggering event's player (CR 603.2).
        cursor.enter("sequence.unless.payer.bound-player");
        let payer = if quantified_subject {
            UnlessPayerNode::QuantifiedPlayer
        } else if guarded.acting_player {
            UnlessPayerNode::ActingPlayer
        } else if guarded.iterated_player {
            cursor.enter("sequence.unless.payer.iterated-player");
            UnlessPayerNode::Bound(BoundPlayerReference::ActingPlayer)
        } else {
            cursor.require(
                guarded.event_player,
                "a player target declared by the guarded action",
            )?;
            recognize_performed_payer(cursor, guarded)?
        };
        if matches!(
            payer,
            UnlessPayerNode::QuantifiedPlayer
                | UnlessPayerNode::ActingPlayer
                | UnlessPayerNode::Bound(BoundPlayerReference::ActingPlayer)
        ) {
            cursor.consume_phrase(&["that", "player"])?;
        }
        (payer, ActingSubject::THIRD_SINGULAR)
    } else if object_related_player_head_length(cursor).is_some() {
        (
            recognize_performed_payer(cursor, guarded)?,
            ActingSubject::THIRD_SINGULAR,
        )
    } else if word(cursor, 0, "they") && !quantified_subject && player.is_some() {
        // `Target player discards two cards unless they discard an artifact
        // card`: `they` names the one player the guarded actions declared.
        cursor.enter("sequence.unless.payer.declared-player");
        cursor.consume("they")?;
        let player = cursor.require_value(player, "the declared player `they` names")?;
        (
            UnlessPayerNode::BoundPlayer(player),
            ActingSubject::THIRD_PLURAL,
        )
    } else if word(cursor, 0, "they") && !quantified_subject && performed_subject {
        // `that source's controller loses that much life unless they
        // sacrifice ...`: `they` names the guarded action's performer.
        cursor.enter("sequence.unless.payer.performer");
        cursor.consume("they")?;
        (UnlessPayerNode::Performer, ActingSubject::THIRD_PLURAL)
    } else if word(cursor, 0, "they") && !quantified_subject && guarded.acting_player {
        // `that player loses 5 life unless they discard a card`, `Mogis
        // deals 2 damage to that player unless they sacrifice a creature`:
        // `they` names the player the guarded action acts on.
        cursor.enter("sequence.unless.payer.acting-player");
        cursor.consume("they")?;
        (UnlessPayerNode::ActingPlayer, ActingSubject::THIRD_PLURAL)
    } else if word(cursor, 0, "they") && !quantified_subject && guarded.iterated_player {
        // `For each opponent, you draw a card unless they pay 2 life`: the
        // member of the pass the loop binds (CR 608.2c).
        cursor.enter("sequence.unless.payer.iterated-player");
        cursor.consume("they")?;
        (
            UnlessPayerNode::Bound(BoundPlayerReference::ActingPlayer),
            ActingSubject::THIRD_PLURAL,
        )
    } else if word(cursor, 0, "they")
        && !quantified_subject
        && let Some(spell) = guarded.countered_spell
    {
        // `counter target spell an opponent controls unless they pay {1}`:
        // the countered spell's controller is the clause's only player.
        cursor.enter("sequence.unless.payer.spell-controller");
        cursor.consume("they")?;
        (
            UnlessPayerNode::ControllerOf(spell),
            ActingSubject::THIRD_PLURAL,
        )
    } else if word(cursor, 0, "they") {
        cursor.enter("sequence.unless.payer.quantified-player");
        cursor.require(
            quantified_subject,
            "a guarded quantified player action whose players `they` names",
        )?;
        cursor.consume("they")?;
        (
            UnlessPayerNode::QuantifiedPlayer,
            ActingSubject::THIRD_PLURAL,
        )
    } else if let Some((quantifier, population)) = quantified_payer {
        cursor.enter("sequence.unless.payer.indefinite-player");
        cursor.require(
            quantifier == PlayerQuantifier::Some,
            "one payer (each player of a population pays or suffers the action, CR 101.4; unsupported)",
        )?;
        cursor.advance_to(cursor.position() + 2)?;
        (
            UnlessPayerNode::AnyOf(population),
            ActingSubject::THIRD_SINGULAR,
        )
    } else {
        return Err(cursor.fail(
            "an `unless` payer (`you`, `its controller`, a bound `that player`) or a state condition",
        ));
    };
    if caused_damage_payment_starts(cursor, form) {
        let amount = recognize_caused_damage_payment(cursor, form, name_links, name_failure)?;
        cursor.enter("sequence.unless.caused-damage.payer");
        cursor.require(
            payer != UnlessPayerNode::QuantifiedPlayer,
            "one payer of a caused-damage `unless` (each player of a population, CR 101.4; unsupported)",
        )?;
        cursor.enter("sequence.unless.complete");
        return Ok(UnlessClauseNode::CausedDamage { payer, amount });
    }
    let verb_start = cursor.position();
    // The source is what `another` excludes only when the controller pays
    // and the guarded clause declares no other object (CR 608.2c).
    let source_is_other_antecedent = payer == UnlessPayerNode::Controller
        && guarded.target.is_none()
        && guarded.event_object.is_none()
        && guarded.countered_spell.is_none()
        && !guarded.event_stack_object;
    let cost = recognize_unless_payment(cursor, payer, form, source_is_other_antecedent)?;
    // `unless they sacrifice a permanent or discard a card`: each written
    // alternative is a whole payment of the same payer (CR 118.12). One
    // action's alternative may elide its verb (`pays {1} or 1 life`).
    let single_action = !matches!(cost, ResolutionCostNode::Sequence(_));
    let mut alternatives = Vec::new();
    while word(cursor, 0, "or") {
        cursor.enter("sequence.unless.alternative-payment");
        let slot = cursor.checkpoint();
        cursor.consume("or")?;
        let gapped = if single_action {
            recognize_gapped_alternative_payment(cursor, form, verb_start, slot)?
        } else {
            None
        };
        alternatives.push(match gapped {
            Some(action) => project_unless_payment(
                cursor,
                payer,
                CostSequenceNode {
                    costs: vec![action],
                    connectors: Vec::new(),
                },
                source_is_other_antecedent,
            )?,
            None => recognize_unless_payment(cursor, payer, form, source_is_other_antecedent)?,
        });
    }
    if matches!(payer, UnlessPayerNode::AnyOf(_)) {
        // The offer to a population holds one instruction.
        cursor.enter("sequence.unless.payer.indefinite-player.payment");
        cursor.require(
            alternatives.is_empty(),
            "one payment offered to several players (alternative payments are unsupported)",
        )?;
    }
    cursor.enter("sequence.unless.complete");
    Ok(UnlessClauseNode::Payment {
        payer,
        cost,
        alternatives,
    })
}

/// Lexical lookahead for a caused-damage payment conjugated for the payer:
/// `has|have SOURCE deal ... damage` (CR 118.12). The causative verb agrees
/// with the payer (`its controller has`, `you|they have`).
fn caused_damage_payment_starts(cursor: &OracleTokenCursor<'_>, form: ActingSubject) -> bool {
    let causative = if form.agreement == super::VerbAgreement::ThirdPersonSingular {
        "has"
    } else {
        "have"
    };
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, causative) && (2..8).any(|offset| word(offset, "deal"))
}

/// `has|have SOURCE deal AMOUNT damage to them` (CR 118.12, 120.3): the
/// ability's own source deals the amount to the payer, `them`. The source
/// is the shared damage-source operand and must be the ability's source;
/// another object (a declared creature, an event object) or a postposed
/// `equal to` amount has no offered-instruction lowering yet and fails
/// explicitly. Returns the amount.
fn recognize_caused_damage_payment(
    cursor: &mut OracleTokenCursor<'_>,
    form: ActingSubject,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<super::NumericExpression> {
    cursor.enter("sequence.unless.caused-damage.causative");
    let causative = if form.agreement == super::VerbAgreement::ThirdPersonSingular {
        "has"
    } else {
        "have"
    };
    cursor.consume(causative)?;
    cursor.enter("sequence.unless.caused-damage.source");
    let source = super::recognize_damage_source_operand(cursor, name_links, name_failure, None)?;
    cursor.require(
        matches!(
            source,
            super::PermanentOperandNode::Reference(super::LocalObjectReference::SourceSelf)
        ),
        "the ability's own source as the object the payer has deal the damage",
    )?;
    cursor.enter("sequence.unless.caused-damage.verb");
    cursor.consume("deal")?;
    cursor.enter("sequence.unless.caused-damage.amount");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| !raw.eq_ignore_ascii_case("damage")),
        "an amount before `damage` (a postposed `equal to` amount is unsupported here)",
    )?;
    let amount = super::recognize_numeric_expression(cursor, None)?;
    cursor.enter("sequence.unless.caused-damage.recipient");
    cursor.consume_phrase(&["damage", "to", "them"])?;
    Ok(amount)
}

/// One payment of the payer: payment actions conjugated for it, joined by
/// `and`, projected onto the resolution cost program.
fn recognize_unless_payment(
    cursor: &mut OracleTokenCursor<'_>,
    payer: UnlessPayerNode,
    form: ActingSubject,
    source_is_other_antecedent: bool,
) -> MachineResult<ResolutionCostNode> {
    cursor.enter("sequence.unless.payment-action");
    cursor.require(
        conjugated_payment_action_starts(cursor, form),
        "a payment action conjugated for the payer (an `unless` state condition is unsupported here)",
    )?;
    let sequence = recognize_conjugated_cost_sequence(
        cursor,
        CostListGrammar {
            comma: false,
            and: true,
        },
        form,
    )?;
    project_unless_payment(cursor, payer, sequence, source_is_other_antecedent)
}

/// Checks the payer's own objects and projects the payment actions onto the
/// resolution cost program.
fn project_unless_payment(
    cursor: &mut OracleTokenCursor<'_>,
    payer: UnlessPayerNode,
    sequence: CostSequenceNode<PaymentActionNode>,
    source_is_other_antecedent: bool,
) -> MachineResult<ResolutionCostNode> {
    // `another` / `other` in the payment names an object other than the
    // one the guarded sentence is about (CR 608.2c). The cost lowering
    // excludes the source, which is that object only when the controller
    // pays and the guarded clause names no other object.
    cursor.enter("sequence.unless.payment-other-antecedent");
    cursor.require(
        source_is_other_antecedent || !sequence.costs.iter().any(payment_excludes_source),
        "`another` in an `unless` payment naming the source (an `another` relative to the guarded clause's object or a non-controller payer is unsupported, CR 608.2c)",
    )?;
    if payer != UnlessPayerNode::Controller {
        cursor.enter("sequence.unless.payer-relative-objects");
        cursor.require(
            sequence.costs.iter().all(payer_relative),
            "objects of the payer's own (`you`/`your` name the ability controller, not this payer)",
        )?;
    }
    let cost = project_resolution_cost_sequence(cursor, sequence)?;
    // `pays {1} for each ...`, `pays {2} plus an additional {1} for each ...`.
    extend_scaled_mana_payment(cursor, cost)
}

/// A payer named by the shared performer subject (`its controller`, `that
/// player`; #10 PlayerRef): the binding the guarded actions proved, read by
/// the same grammar as a performed clause. A performer the frame has no
/// payer lowering for (an owner, a population, an event player) fails
/// explicitly instead of approximating.
fn recognize_performed_payer(
    cursor: &mut OracleTokenCursor<'_>,
    guarded: &UnlessGuardedActions,
) -> MachineResult<UnlessPayerNode> {
    let context = PerformerContext {
        player_antecedent: guarded
            .player
            .map(|binding| PlayerBinding(binding.effect_index)),
        // Without a declared player, `that player` is the event's (CR 603.2).
        event_player: guarded.event_player && guarded.player.is_none(),
        defending_player: false,
        attack_event: false,
        object_antecedent: guarded
            .target
            .map(|binding| ObjectSubjectAntecedent {
                reference: PermanentEffectReference::Target(binding),
                selector: guarded.target_selector.clone(),
            })
            .or_else(|| guarded.event_object.clone()),
        object_player_antecedent: None,
        player_set_antecedent: None,
        performance_producer: None,
        sentence_performer: None,
    };
    let (performer, _) = recognize_performer(cursor, &context)
        .ok_or_else(|| cursor.fail("an `unless` payer the performer grammar names"))??;
    cursor.enter("sequence.unless.payer.binding");
    match performer {
        PerformerNode::Player(PlayerEffectSubject::Bound(PlayerBinding(effect_index))) => {
            Ok(UnlessPayerNode::BoundPlayer(PlayerTargetBinding {
                effect_index,
            }))
        }
        PerformerNode::Player(PlayerEffectSubject::ObjectRelation {
            relation: ObjectPlayerRelation::Controller,
            object: PermanentEffectReference::Target(binding),
        }) => Ok(UnlessPayerNode::ControllerOf(binding)),
        // The triggering event's player (CR 603.2).
        PerformerNode::Player(PlayerEffectSubject::EventPlayer) => {
            Ok(UnlessPayerNode::Bound(BoundPlayerReference::EventPlayer))
        }
        // The controller of the event's object or of the permanent the
        // source is attached to (CR 109.4), read on resolution.
        PerformerNode::Player(PlayerEffectSubject::ObjectRelation {
            relation: ObjectPlayerRelation::Controller,
            object:
                object @ (PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent)
                | PermanentEffectReference::Attached(_)),
        }) => Ok(UnlessPayerNode::Bound(BoundPlayerReference::ObjectRelation {
            relation: ObjectPlayerRelation::Controller,
            object,
        })),
        _ => Err(cursor.fail(
            "an `unless` payer with a lowering (the controller of a declared target, or a declared player)",
        )),
    }
}

/// True when the payment chooses objects `another` / `other` than the source.
fn payment_excludes_source(payment: &PaymentActionNode) -> bool {
    let excludes = |objects: &PaymentObjectsNode| matches!(objects, PaymentObjectsNode::Chosen(chosen) if chosen.exclude_source);
    match payment {
        PaymentActionNode::Tap(objects)
        | PaymentActionNode::Sacrifice(objects)
        | PaymentActionNode::Discard(objects)
        | PaymentActionNode::Untap(objects)
        | PaymentActionNode::ReturnToHand(objects)
        | PaymentActionNode::Exert(objects)
        | PaymentActionNode::Exile { objects, .. }
        | PaymentActionNode::Reveal { objects, .. }
        | PaymentActionNode::PutInLibrary { objects, .. } => excludes(objects),
        PaymentActionNode::TapTotalPower(tap) => tap.exclude_source,
        PaymentActionNode::Pay(_)
        | PaymentActionNode::Blight { .. }
        | PaymentActionNode::RemoveCounters(_)
        | PaymentActionNode::PutCounters(_)
        | PaymentActionNode::Mill { .. }
        | PaymentActionNode::KeywordAction(_) => false,
    }
}

/// True when the action reads only the payer's own resources: no `you
/// control`, `your graveyard`, counter holder or source object that names the
/// ability controller's objects instead.
fn payer_relative(payment: &PaymentActionNode) -> bool {
    let chosen_relative = |objects: &PaymentObjectsNode| match objects {
        PaymentObjectsNode::Source(_) => false,
        // `your hand`, `your library`, `your graveyard`: the payer's zones.
        PaymentObjectsNode::Designated(_) => true,
        PaymentObjectsNode::Chosen(chosen) => match &chosen.filter {
            PaymentObjectFilter::Permanents(object) => object.controller.is_none(),
            PaymentObjectFilter::Cards(_) => true,
        },
    };
    match payment {
        PaymentActionNode::Pay(_) | PaymentActionNode::Blight { .. } => true,
        PaymentActionNode::Sacrifice(objects) | PaymentActionNode::Discard(objects) => {
            chosen_relative(objects)
        }
        // Tapped permanents and counter holders are written `you control`;
        // exiled cards come `from your` zone; a source belongs to the ability.
        PaymentActionNode::Tap(_)
        | PaymentActionNode::TapTotalPower(_)
        | PaymentActionNode::Exile { .. }
        | PaymentActionNode::RemoveCounters(_)
        | PaymentActionNode::Untap(_)
        | PaymentActionNode::ReturnToHand(_)
        | PaymentActionNode::PutCounters(_)
        | PaymentActionNode::Reveal { .. }
        | PaymentActionNode::PutInLibrary { .. }
        | PaymentActionNode::Exert(_) => false,
        PaymentActionNode::Mill { .. } => true,
        // A keyword action's definition names the performer's own objects
        // (CR 701.4a, 701.59a, 701.61a, 701.67a).
        PaymentActionNode::KeywordAction(_) => true,
    }
}

/// `(two energy counters)` after `unless they pay {E}{E}` (CR 207.2,
/// 107.14): reminder text that restates the clause's one player-counter
/// payment, its count and its counter name. The parent claims the
/// parenthetical only before the sentence end; any other parenthetical (a
/// mana payment, an alternative payment, another count or counter) is not
/// a restatement of this payment and fails here.
pub(in crate::oracle::canonical) fn recognize_unless_payment_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    clause: &UnlessClauseNode,
) -> MachineResult<()> {
    cursor.enter("sequence.unless.reminder-text");
    let payment = match clause {
        UnlessClauseNode::Payment {
            cost: ResolutionCostNode::Payment(super::ResourcePaymentNode::PlayerCounters(payment)),
            alternatives,
            ..
        } if alternatives.is_empty() => match payment.count {
            super::NumericAtom::Integer(count) => Some((payment, count)),
            super::NumericAtom::VariableX => None,
        },
        _ => None,
    };
    let (payment, paid) = cursor.require_value(
        payment,
        "a single player-counter payment the reminder restates",
    )?;
    cursor.consume("(")?;
    cursor.enter("sequence.unless.reminder-text.count");
    let count = cursor.peek().and_then(|raw| {
        raw.parse::<i64>()
            .ok()
            .or_else(|| super::super::parse_number_word(raw))
    });
    cursor.require(
        count == Some(paid),
        "the count of the counters the payment removes",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.enter("sequence.unless.reminder-text.counter");
    let counter = super::recognize_player_counter_name(cursor)?;
    cursor.require(
        counter == payment.counter,
        "the counter name of the payment",
    )?;
    cursor.consume(if paid == 1 { "counter" } else { "counters" })?;
    cursor.consume(")")?;
    Ok(())
}

#[cfg(test)]
#[path = "unless_clause_tests.rs"]
mod tests;
