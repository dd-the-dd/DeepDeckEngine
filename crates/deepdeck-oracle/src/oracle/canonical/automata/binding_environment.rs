//! One binding environment for references (`docs/oracle-binding-environment.md`).
//!
//! The ability frame publishes what its event names (the event player, the
//! defending player, the other combatant); the effect program adds the lexical
//! antecedents of the position being read (the singular object and the player
//! of the previous actions). Every reference child resolves `that player`,
//! `defending player`, `its controller`, `that NOUN's owner`, `it` and `that
//! NOUN` against this one environment instead of a parameter of its own.
//! Nothing is guessed: an absent slot is a committed diagnostic.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    AttachedObjectRole, CardZoneName, EffectRecognitionContext, GrammaticalNumber,
    NumericExpression, ObjectCardType, ObjectKind, ObjectPlayerRelation, ObjectPredicate,
    ObjectSubjectAntecedent, PermanentEffectReference, PermanentSubjectScope, PlayerBinding,
    PlayerEffectSubject, SelectorNumericProperty, TargetNominal, TargetSelector,
    TypedObservedEventObject, selector_implies_nominal,
};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, CharacteristicLexeme, ObjectCharacteristic, lookup_card_type,
    lookup_creature_subtype, lookup_noncreature_subtype, lookup_object_characteristic,
    lookup_object_domain, lookup_object_selector_lexeme,
};
use crate::oracle::model::RecognizedEntity;

/// The object an event record binds, with the predicate the event wrote for
/// it. A nominal anaphor (`that creature`) must follow from that predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EventObjectSlot {
    pub reference: PermanentEffectReference,
    pub predicate: ObjectPredicate,
    /// The object is the grammatical subject of the event (`a creature
    /// attacks`, `a creature dies`), so a bare `it` can name it. A damaged
    /// recipient is named only with its nominal (`that creature`).
    pub subject: bool,
    /// The event moved the object off the battlefield (`a creature dies`):
    /// its last known information still answers property and player reads,
    /// but it is no longer a permanent an action can operate on (CR 400.7,
    /// 700.4). The card it became is the frame's `event_card`.
    pub departed: bool,
    /// The controller relation the event wrote for the object (`a creature
    /// an opponent controls`): the player `that player` names (CR 108.4).
    pub controller: Option<super::ObjectControllerScope>,
}

impl EventObjectSlot {
    fn implies(&self, nominal: TargetNominal) -> bool {
        self.names(&[nominal])
    }

    /// The event's predicate names the nominal: the event writes the noun of
    /// an attached object itself (`enchanted land becomes tapped`, `the
    /// upkeep of enchanted creature's controller`), as a lexical antecedent.
    pub(in crate::oracle::canonical) fn names(&self, nominals: &[TargetNominal]) -> bool {
        // The linking ability, not this one, wrote the noun of a linked
        // permanent (CR 607.2a): its nominal restates it, as `enchanted
        // Mountain` restates an enchant restriction.
        self.reference
            == PermanentEffectReference::Observed(TypedObservedEventObject::SourceLinkedPermanent)
            || predicate_names_nominals(&self.predicate, nominals)
    }
}

/// The references the ability frame binds from its typed event. Only the
/// trigger parent sets them; every other frame leaves them unbound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct FrameBindings {
    /// The event records exactly one player (`that player`, CR 603.2).
    pub event_player: bool,
    /// The event is an attack that records the attacked player (CR 506.2).
    pub defending_player: bool,
    /// The ability wrote `defending player` before the window this frame
    /// reads (a permission body bounded to its own sentence): the lexical
    /// antecedent a later `that player` restates. Set only by a parent that
    /// windows the ability's tokens, from the tokens the window omits.
    pub defending_player_written: bool,
    /// The event is an attack declaration (CR 508.1): its attacking player
    /// is the active player (CR 506.2), whom `that attacking player` names.
    pub attack_event: bool,
    /// The event is a block whose every branch names the other combatant.
    pub combat_counterpart: bool,
    /// The combat role every branch of that block event gives the other
    /// combatant (`becomes blocked by a creature`: the blocking creature;
    /// `blocks a creature`: the blocked, attacking creature, CR 509.1).
    /// `None` when the branches disagree or no counterpart is recorded; a
    /// role description (`the blocking creature`) then fails explicitly.
    /// Only the trigger parent sets it (`counterpart_combat_role`).
    pub combat_counterpart_role: Option<CounterpartCombatRole>,
    /// The predicate every branch of that block event wrote for the other
    /// combatant (`blocks a Goblin`, `becomes blocked by a Wall`), which a
    /// nominal (`that Goblin`) must follow from. `None` when the branches
    /// disagree. Only the trigger parent sets it (`counterpart_predicate`).
    pub combat_counterpart_predicate: Option<ObjectPredicate>,
    /// The object the event record binds (`that creature`, `that land's
    /// controller` when no lexical antecedent has that nominal).
    pub event_object: Option<EventObjectSlot>,
    /// The named actions of the event's verb union, in written order
    /// (`Whenever you waterbend, earthbend, firebend, or airbend`): what
    /// `you've done all four this turn` counts. Only the trigger parent sets
    /// it; empty otherwise.
    pub event_named_actions: Vec<&'static str>,
    /// The event is the cast of one spell (`that spell`).
    pub event_spell: bool,
    /// The event is the cast or the copy of one spell (`Whenever you cast or
    /// copy an instant or sorcery spell`, CR 707.10): a copy has no cast
    /// record, but both records keep the spell's mana value, which `that
    /// spell's mana value` reads (`spell_mana_value_recorded`). Only the
    /// trigger parent sets it.
    pub event_spell_copy: bool,
    /// The predicate the spell a cast record binds satisfies (`Whenever you
    /// cast a creature spell`): the permanent that spell becomes is named
    /// `that creature` only when the predicate implies the nominal
    /// (`cast_spell_entry.rs`, CR 400.7, 608.3f). Set with `event_spell`;
    /// `None` otherwise.
    pub event_spell_predicate: Option<ObjectPredicate>,
    /// The event is the cast of the ability's own source spell (`When you
    /// cast this spell`, CR 601.2i): `this spell` / `it` name that spell.
    pub source_spell_cast: bool,
    /// The event moved its object into this public zone, where the ability
    /// can still find the card it became (CR 400.7, 603.6c): `it` / `that
    /// card` in a card action when the program observed no other card.
    pub event_card: Option<CardZoneName>,
    /// A static combat restriction checks its condition for each combat it
    /// restricts: `defending player` names the player the restricted
    /// creature attacks or would attack (CR 506.2, 508.1c, 509.1b). Only
    /// the static combat-restriction parent sets it.
    pub combat_defending_player: bool,
    /// The amount being read is that of a static change of the source's own
    /// power or toughness: `defending player` names the player the source is
    /// attacking now (CR 506.2, 611.3a). Only the static amount parent sets
    /// it.
    pub attacked_player_amount: bool,
    /// The card selector of the permanent an earlier program step put onto
    /// the battlefield, when a following independent step inherits that
    /// moved permanent as its antecedent (`inherit_program_step_antecedents`,
    /// CR 400.7, 608.2c). Only the program parent sets it; `None` otherwise.
    pub inherited_moved_selector: Option<TargetSelector>,
    /// The tokens the last action of an earlier program step created, when
    /// a following independent step inherits them as its object set (`You
    /// may pay {2}. If you do, create a 1/1 white Soldier creature token.
    /// That token gains haste`, CR 111.1, 608.2c). The lowering binds the
    /// creation the reader names (`bind_created_token_readers`); when the
    /// creation did not happen the binding names no object. Only the program
    /// parent sets it (`inherit_program_step_antecedents`); `None` otherwise.
    pub inherited_created_tokens: Option<ObjectSetAntecedent>,
    /// The token index where a replacing sentence's postposed `instead`
    /// was written (`If COND, NAME deals 4 damage instead.`). Only the
    /// replacing parent sets it (`recognize_replacing_sequence`); a damage
    /// frame whose recipient is omitted exactly there restates the replaced
    /// damage's recipient (CR 608.2c). `None` otherwise.
    pub replacing_instead_at: Option<usize>,
    /// The number the payer chose while paying a cost of this activation
    /// (`remove any number of storage counters`, CR 601.2h via 602.2b),
    /// which `for each counter removed this way` / `that many` restate.
    /// Only the activation parent sets it from its own typed costs
    /// (`quantity_slot.rs`); `None` otherwise.
    pub cost_chosen_amount: Option<super::CostChosenAmountSlot>,
    /// The one object the producing instruction of an outcome selected or
    /// moved (`you may reveal the top card of your library. If you do, ...
    /// that card's mana value`, `Discard a card. When you discard a nonland
    /// card this way, ...`, CR 603.12, 608.2c), keyed in
    /// the disjoint `PRIOR_STEP_RESULT_OFFSET` index space so it never
    /// names an action of the outcome body itself. Only the outcome parent
    /// sets it (`with_prior_step_result`), and only numeric property
    /// readers consume it; the outcome lowering binds the producer
    /// (`resolve_prior_step_result_readers`). A resolution cost (`you may
    /// sacrifice a creature`) produces the object its payment moved
    /// (`with_resolution_cost_result`); the optional-cost lowering binds it
    /// to the object the runtime records when the cost is paid
    /// (`bindPaidObject`). `None` otherwise.
    pub prior_step_result: Option<ActionResultObject>,
    /// The one permanent target the producing instruction of an `If you do`
    /// outcome declared (`you may put three +1/+1 counters on target land
    /// you control. If you do, that land becomes ...`, CR 115.1, 601.2c),
    /// keyed in the `PRIOR_STEP_RESULT_OFFSET` index space. Targets are
    /// declared for the whole ability, so the body may name it; a reader
    /// takes it only when no antecedent of the body matches
    /// (`resolve_nominal_antecedent`, `resolve_pronoun_antecedent`). Only the
    /// outcome parent sets it (`with_prior_step_target`). `None` otherwise.
    pub prior_step_target: Option<DeclaredTargetAntecedent>,
    /// The kind of permanent the producing instruction of an `If you do`
    /// outcome proved the ability's source attached to (`you may pay {1}{G}
    /// if this permanent is attached to a creature you control. If you do,
    /// create a token that's a copy of that creature`, CR 301.5a, 303.4a,
    /// 608.2c): the selector of the condition's anchor query. The body's
    /// nominal anaphor names the permanent the source is attached to when no
    /// nearer antecedent has its nominal (`resolve_nominal_antecedent`).
    /// Only the outcome parent sets it (`with_producer_attachment_host`).
    pub attachment_host: Option<TargetSelector>,
    /// The event is an object becoming the target of a spell or ability
    /// (CR 115.1): its record names the targeting stack object and that
    /// object's controller (`that spell or ability's controller`). Only the
    /// trigger parent sets it.
    pub targeting_stack: bool,
    /// The one object a chosen cost of this activation paid with (`{T},
    /// Sacrifice another creature: Draw X cards, where X is that
    /// creature's power`, CR 602.2b, 608.2h): the farthest singular
    /// antecedent of the activation's effect, named only when no object of
    /// the program or the frame has the nominal. Only the activation parent
    /// sets it from its own typed costs (`cost_paid_object_slot`); `None`
    /// otherwise.
    pub cost_paid_object: Option<super::CostPaidObjectSlot>,
    /// The body of an `If you do` / `When you do` outcome is being read: the
    /// producing instruction's measured amount (the number it chose, the
    /// objects it affected) is the antecedent of a `that many` / `that much`
    /// written by the body's first action (CR 608.2c, 603.12). Only the
    /// outcome parent sets it (`with_prior_step_amount`); the outcome
    /// lowering binds the reader or fails (`resolve_prior_step_quantity_readers`).
    pub prior_step_amount: bool,
    /// A later action of a population's coordinated action list is being
    /// read (`Each player discards any number of cards, then draws that many
    /// cards`): its `that many` / `that much` and `the greatest number of
    /// NOUN a player VERBed this way` restate what each member's earlier
    /// action produced (CR 608.2c, 101.4), not an action of the enclosing
    /// program. Only the quantified-player parent sets it
    /// (`read_member_step_action`); its lowering binds the reader to the
    /// preceding member action or fails (`bind_member_step_quantities`).
    pub member_step_amount: bool,
    /// The objects a batch event records as one occurrence (`Whenever one
    /// or more creatures attack`, `Whenever you attack with two or more
    /// creatures`, CR 508.1, 603.2c): the antecedent of a plural `those
    /// creatures`, `they` or `each of them` of the body when no action of
    /// the program produced a nearer set (`event_object_set`). Only the
    /// trigger parent sets it, from the typed event; the runtime records
    /// the matched objects under `EVENT_OBJECT_SET_DECISION`.
    pub event_objects: Option<ObjectSetAntecedent>,
    /// The event is one source dealing damage (`Whenever a source deals
    /// damage to this creature`, CR 120.1, 603.2): its record keeps that
    /// source's controller when it dealt the damage, the player `that
    /// source's controller` names (`performer.rs`). Only the trigger parent
    /// sets it.
    pub damage_source: bool,
    /// The program is what a damage prevention does immediately afterward
    /// (CR 615.5): the event amount is the damage `prevented this way`. Only
    /// the prevention parent sets it (`prevention_rider.rs`).
    pub prevented_damage: bool,
    /// The one other player who performed the producing instruction of an
    /// `If the player does` / `If they don't` outcome (`that permanent's
    /// controller may sacrifice a land. If the player does, they ...`, CR
    /// 608.2c): the antecedent of the body's `they` / `that player` / `the
    /// player`. Only the outcome parent sets it
    /// (`effect_program::with_prior_step_performer`); the performer reader
    /// consumes it (`performer.rs`). `None` otherwise.
    pub prior_step_performer: Option<super::PlayerEffectSubject>,
    /// The damage source event wrote a controller relation naming another
    /// player (`a source an opponent controls deals damage to you`, CR 109.4,
    /// 120.1): with `damage_source`, the player `that player` names is the
    /// source's controller the event records (`performer.rs`). Only the
    /// trigger parent sets it.
    pub damage_source_other_player: bool,
    /// The event put its one object into the graveyard of a player it wrote
    /// as `a player's` / `an opponent's` (or `a graveyard`), never `your`
    /// (`Whenever a card is put into an opponent's graveyard from anywhere,
    /// ... that player loses 2 life`, CR 400.3, 404.1): that graveyard is
    /// its owner's, so `that player` names the owner. A departed permanent
    /// answers it as last known information (`ownerOf` the event permanent,
    /// CR 603.10a); an arriving card's record names its owner as the
    /// triggering player. Only the trigger parent sets it, and only for a
    /// per-object occurrence.
    pub graveyard_holder: bool,
    /// The singular permanent targets earlier independent steps of the
    /// program declared (`You may untap target creature. That creature
    /// gains haste`), and the stack object they retargeted or copied
    /// (`step_stack_target`): targets are declared with the whole ability
    /// (CR 601.2c), so a later step's nominal anaphor names them. Keyed in the
    /// step-target space (`step_target_binding`); only the program parent
    /// sets it (`inherit_program_step_antecedents`).
    pub inherited_step_targets: Vec<DeclaredTargetAntecedent>,
}

/// The index space of a producer result read across an outcome connector:
/// `PRIOR_STEP_RESULT_OFFSET + i` names action `i` of the producing
/// instruction, disjoint from the outcome body's own action indexes.
pub(in crate::oracle::canonical) const PRIOR_STEP_RESULT_OFFSET: usize = 1 << 20;

/// The context an outcome body (`If you do, ...`, `When you do, ...`) is
/// read in, with the one object its producing instruction selected or moved
/// as the frame's prior-step result (CR 603.12, 608.2c). The producer's
/// result is the same `program_action_result` its own later actions would
/// read; a producer without one publishes nothing.
pub(in crate::oracle::canonical) fn with_prior_step_result(
    mut context: EffectRecognitionContext,
    producer: &super::EffectSequenceNode,
) -> EffectRecognitionContext {
    context.frame.prior_step_result =
        super::permanent_subject::outcome_program_result(&producer.effects)
            .filter(|result| result.number == GrammaticalNumber::Singular)
            .map(|mut result| {
                result.reference.effect_index += PRIOR_STEP_RESULT_OFFSET;
                result
            });
    context
}

/// The producer index, in the `PRIOR_STEP_RESULT_OFFSET` space, of the one
/// object a resolution cost paid with: disjoint from every action index of a
/// producing instruction, so the outcome lowering of an instruction never
/// claims it and the optional-cost lowering binds only it
/// (`bind_resolution_cost_readers`).
pub(in crate::oracle::canonical) const RESOLUTION_COST_PRODUCER: usize = 1 << 19;

/// The one object a resolution cost moves out of its zone when it is paid
/// (CR 118.3, 701.21a, 701.9a): a sacrificed or returned permanent the
/// payer chose, a discarded or exiled card. Its selector is what the
/// payment's choice guarantees. A blighted creature (CR 701.65a) is the one
/// object a payment changes without moving it: it stays the same permanent.
/// A sequence names one only when exactly one of its parts chooses an
/// object; a payment of mana, life, other counters or a tap moves nothing (a tapped permanent stays itself, its reader is
/// `the tapped NOUN`).
fn resolution_cost_result(cost: &super::ResolutionCostNode) -> Option<ActionResultObject> {
    use super::ResolutionCostNode as Cost;
    let card = |filter: &ObjectPredicate| {
        TargetSelector::Object(ObjectPredicate::Intersection(vec![
            ObjectPredicate::ObjectKind(ObjectKind::Card),
            filter.clone(),
        ]))
    };
    let mut permanent = false;
    let (selector, verb) = match cost {
        // `you may blight 1. If you do, ... the blighted creature`: the
        // creature the payer put the counters on, still on the battlefield.
        Cost::Blight { .. } => {
            permanent = true;
            (
                TargetSelector::Object(ObjectPredicate::CardType(ObjectCardType::Creature)),
                super::ActionResultVerb::Blighted,
            )
        }
        Cost::Sacrifice { object, .. } => (
            TargetSelector::Object(object.predicate.clone()),
            super::ActionResultVerb::Sacrificed,
        ),
        Cost::ReturnToHand { object, .. } => (
            TargetSelector::Object(object.predicate.clone()),
            super::ActionResultVerb::Returned,
        ),
        Cost::DiscardCard { filter } => (card(filter), super::ActionResultVerb::Discarded),
        Cost::ExileCard { filter, .. } => (card(filter), super::ActionResultVerb::Exiled),
        Cost::Sequence(parts) => {
            let mut produced = parts.iter().filter_map(resolution_cost_result);
            let one = produced.next()?;
            return produced.next().is_none().then_some(one);
        }
        _ => return None,
    };
    Some(ActionResultObject {
        reference: super::ActionResultReference {
            effect_index: PRIOR_STEP_RESULT_OFFSET + RESOLUTION_COST_PRODUCER,
            permanent,
        },
        selector,
        number: GrammaticalNumber::Singular,
        verb: Some(verb),
    })
}

/// The context of the outcome body of an optional resolution cost (`you
/// may sacrifice another creature. When you do, ... that creature's
/// power`, CR 603.12, 608.2c): the object the payment moved is the
/// producer result its numeric reads name, as an instruction's result is
/// (`with_prior_step_result`). A declined outcome observes no payment and
/// is given none; a cost that moves no object publishes nothing.
pub(in crate::oracle::canonical) fn with_resolution_cost_result(
    mut context: EffectRecognitionContext,
    cost: &super::ResolutionCostNode,
    outcome: PerformanceOutcome,
) -> EffectRecognitionContext {
    if outcome != PerformanceOutcome::Declined {
        context.frame.prior_step_result = resolution_cost_result(cost);
    }
    context
}

/// The context of an `If you do` body with the one permanent target its
/// producing instruction declared as the frame's prior-step target (CR
/// 115.1, 601.2c). Several declared permanent targets are no single
/// antecedent and publish nothing; a reflexive body chooses its own targets
/// when it is put on the stack (CR 603.12) and is not given one.
pub(in crate::oracle::canonical) fn with_prior_step_target(
    mut context: EffectRecognitionContext,
    producer: &super::EffectSequenceNode,
) -> EffectRecognitionContext {
    let declared = program_declared_objects(&producer.effects);
    context.frame.prior_step_target = match declared.as_slice() {
        [target] => {
            let mut target = target.clone();
            target.binding.effect_index += PRIOR_STEP_RESULT_OFFSET;
            Some(target)
        }
        _ => None,
    };
    context
}

/// The context of an `If you do` body whose producing sentence gated its
/// instruction on the ability's source being attached to a permanent of a
/// query (`you may pay {1}{G} if this permanent is attached to a creature
/// you control. If you do, ... that creature`, CR 301.5a, 303.4a, 608.2c):
/// the body may name that permanent by a nominal the anchor query
/// guarantees. The runtime reads the permanent the source is attached to as
/// the body resolves; a sentence without such a condition publishes nothing.
pub(in crate::oracle::canonical) fn with_producer_attachment_host(
    mut context: EffectRecognitionContext,
    producer: &super::EffectSequenceNode,
) -> EffectRecognitionContext {
    context.frame.attachment_host = producer
        .conditionals
        .iter()
        .find_map(|conditional| attachment_host_selector(&conditional.condition));
    context
}

/// The anchor selector of a condition that proves the source attached to a
/// permanent: an atom, or one conjunct of a conjunction (each conjunct
/// holds when the instruction is performed). A disjunction or a negation
/// proves no attachment.
fn attachment_host_selector(condition: &super::ConditionNode) -> Option<TargetSelector> {
    match condition {
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node)) => {
            match &node.object {
                super::ConditionObjectReference::Permanent(PermanentEffectReference::Source(_)) => {
                    attached_anchor_selector(&node.predicate)
                }
                _ => None,
            }
        }
        super::BooleanConditionNode::And(operands) => {
            operands.iter().find_map(attachment_host_selector)
        }
        _ => None,
    }
}

/// `attached to a creature you control`: the selector of the anchor query
/// an attachment relation of the predicate (or of one operand of its
/// intersection) names.
fn attached_anchor_selector(predicate: &ObjectPredicate) -> Option<TargetSelector> {
    match predicate {
        ObjectPredicate::Relation(super::ObjectRelation::Related(related))
            if related.kind == super::ObjectRelationKind::AttachedTo =>
        {
            match &related.anchor {
                super::RelationAnchor::Query(query) => {
                    Some(TargetSelector::Object(query.predicate.clone()))
                }
                _ => None,
            }
        }
        ObjectPredicate::Intersection(operands) => {
            operands.iter().find_map(attached_anchor_selector)
        }
        _ => None,
    }
}

/// The producer's declared permanent target when it names `nominals`
/// (every nominal of a pronoun: `nominals` empty).
fn prior_step_target_reference(
    environment: &BindingEnvironment,
    nominals: &[TargetNominal],
) -> Option<PermanentEffectReference> {
    environment
        .frame
        .prior_step_target
        .as_ref()
        .filter(|target| nominals.is_empty() || selector_names_nominals(&target.selector, nominals))
        .map(|target| PermanentEffectReference::Target(target.binding))
}

/// The producer result a numeric property read of an outcome body names
/// (`that creature's power`, `its mana value`) when the body itself has no
/// nearer lexical antecedent: no object an action of the body selected or
/// moved, and no declared target, moved permanent or action result as its
/// singular object. `nominals` empty is the possessive `its`. The body's
/// enclosing ability subject (the source, the event's object) is farther
/// than the instruction the connector just named (CR 608.2c).
fn prior_step_property_antecedent(
    environment: &BindingEnvironment,
    nominals: &[TargetNominal],
) -> Option<PermanentEffectReference> {
    let prior = environment.frame.prior_step_result.as_ref()?;
    // A possessive names the clause subject and the program's singular
    // object first (`it deals damage equal to its power`); a nominal
    // anaphor names neither by default, only an antecedent with its noun.
    let nearer = environment.result_object.is_some()
        || (nominals.is_empty() && (environment.subject.is_some() || environment.object.is_some()))
        || environment.object.as_ref().is_some_and(|object| {
            matches!(
                object.reference,
                PermanentEffectReference::Target(_)
                    | PermanentEffectReference::TargetSet(_)
                    | PermanentEffectReference::ActionResult(_)
                    | PermanentEffectReference::Observed(
                        TypedObservedEventObject::MovedOntoBattlefield
                            | TypedObservedEventObject::CreatedTokens
                    )
            )
        });
    if nearer {
        return None;
    }
    (nominals.is_empty() || prior.names(nominals)).then(|| prior.permanent_reference())
}

/// The producer result a possessive `its PROPERTY` of an outcome body
/// names when the body has no nearer antecedent
/// (`prior_step_property_antecedent`).
pub(in crate::oracle::canonical) fn prior_step_possessive_antecedent(
    environment: &BindingEnvironment,
) -> Option<PermanentEffectReference> {
    prior_step_property_antecedent(environment, &[])
}

/// The object a chosen cost of the activation paid with, when the program
/// and the frame left a property read unresolved (`unresolved` is the
/// resolver's diagnostic): the farthest producer of the one registry order
/// (CR 602.2b, 608.2h). A plural set nearer than it is a number mismatch,
/// never skipped for the cost. `nominals` empty is the possessive `its`.
pub(in crate::oracle::canonical) fn cost_paid_antecedent<'a>(
    environment: &'a BindingEnvironment,
    nominals: &[TargetNominal],
    unresolved: &str,
) -> Option<&'a super::CostPaidObjectSlot> {
    if unresolved == PLURAL_SET_FOR_SINGULAR {
        return None;
    }
    environment
        .frame
        .cost_paid_object
        .as_ref()
        .filter(|slot| nominals.is_empty() || slot.names(nominals))
}

/// The card target a card zone change of the program declared and moved
/// (`program_card_target`), as the object that action moved: a reader of its
/// characteristics names it by `card` or by a card type its declared
/// predicate guarantees. A card keeps its characteristics outside the
/// battlefield (CR 400.7 changes its identity, not what it is), so the move
/// itself is the producer the lowering binds (`plan_action_result_objects`:
/// the move's one declared card). A move onto the battlefield made it a
/// permanent: that is the moved-permanent antecedent, never this one.
fn moved_card_target_reference(
    environment: &BindingEnvironment,
    nominal: TargetNominal,
) -> Option<PermanentEffectReference> {
    let target = environment.card_target.as_ref()?;
    let names = nominal == TargetNominal::Domain(ObjectKind::Card)
        || (matches!(nominal, TargetNominal::CardType(_))
            && selector_names_nominals(&target.selector, &[nominal]));
    names.then_some(PermanentEffectReference::ActionResult(
        super::ActionResultReference {
            effect_index: target.binding.effect_index,
            permanent: false,
        },
    ))
}

/// The combat role of the other combatant a block event records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CounterpartCombatRole {
    /// The creature that blocked the event's subject (`becomes blocked by
    /// a creature`): `the blocking creature`.
    Blocker,
    /// The creature the event's subject blocked (`blocks a creature`):
    /// `the blocked creature`, `the attacking creature` (CR 509.1a).
    Attacker,
}

/// The one combat role every block branch of a source event gives its
/// counterpart (`event_frame`). Branches with different roles (`blocks or
/// becomes blocked by a creature`) record no single role: only `the other
/// creature` names that counterpart.
pub(in crate::oracle::canonical) fn counterpart_combat_role(
    event: &super::GenericTriggerEventNode,
) -> Option<CounterpartCombatRole> {
    let super::GenericTriggerEventNode::SourceEvent(node) = event else {
        return None;
    };
    let mut roles = node.verbs.iter().map(|verb| match verb {
        super::SourceEventVerb::BecameBlocked => Some(CounterpartCombatRole::Blocker),
        super::SourceEventVerb::Blocked => Some(CounterpartCombatRole::Attacker),
        _ => None,
    });
    let first = roles.next()??;
    roles.all(|role| role == Some(first)).then_some(first)
}

/// The object predicate every counterpart branch of a source block event
/// wrote (`blocks or becomes blocked by a Wall`): the description a later
/// nominal of the other combatant restates (CR 509.1, 608.2c).
pub(in crate::oracle::canonical) fn counterpart_predicate(
    event: &super::GenericTriggerEventNode,
) -> Option<ObjectPredicate> {
    let super::GenericTriggerEventNode::SourceEvent(node) = event else {
        return None;
    };
    let mut predicates = node.verbs.iter().map(|verb| {
        node.modifiers.iter().find_map(|modifier| match modifier {
            super::SourceEventModifier::Counterpart(counterpart) if counterpart.verb == *verb => {
                Some(&counterpart.query.predicate)
            }
            _ => None,
        })
    });
    let first = predicates.next()??;
    predicates
        .all(|predicate| predicate == Some(first))
        .then(|| first.clone())
}

impl FrameBindings {
    pub(in crate::oracle::canonical) fn from_context(context: &EffectRecognitionContext) -> Self {
        context.frame.clone()
    }

    /// The event's record keeps the mana value of one spell it cast or
    /// copied (`triggeringSpellManaValue`, CR 601.2i, 707.10).
    pub(in crate::oracle::canonical) fn spell_mana_value_recorded(&self) -> bool {
        self.event_spell || self.event_spell_copy
    }
}

/// The frame bindings plus the lexical antecedents at one program position.
#[derive(Clone, Debug, Default)]
pub(in crate::oracle::canonical) struct BindingEnvironment {
    pub frame: FrameBindings,
    /// The amount being read is that of a static cost modification of a
    /// spell population (CR 601.2f): `that spell` names the spell whose cost
    /// is being determined (`DescribedObject::CostedSpell`).
    pub costed_spell: bool,
    /// A previous action opened a lexical object scope (even an exhausted
    /// one); the frame's event objects are then no longer the default.
    pub local_object_scope: bool,
    /// The singular object `it` / `that NOUN` / `its controller` names.
    pub object: Option<ObjectSubjectAntecedent>,
    /// The player an earlier `target player` declared (`that player`).
    pub player: Option<PlayerBinding>,
    /// The subject of the clause being read (the object that deals damage):
    /// a possessive `its` in its arguments names it. Installed by the clause
    /// parent around its arguments only.
    pub subject: Option<PermanentEffectReference>,
    /// `subject` is the member of a distributive plural subject the parent
    /// iterates (`Up to two target creatures each deal damage equal to
    /// their power`, CR 608.2c): the plural possessive `their` names that
    /// member. Installed only by [`with_distributive_member_subject`].
    pub distributive_subject: bool,
    /// The selector that declared the clause subject, when this action's
    /// own single target is that subject (`Target creature an opponent
    /// controls deals damage ...`). It is read only while its reference is
    /// still `subject`, so an inner clause that replaces the subject never
    /// inherits it. Installed by [`with_damage_source_subject`].
    pub subject_declaration: Option<ObjectSubjectAntecedent>,
    /// The index of the action being read in the enclosing program; a
    /// target declared by this action binds to it.
    pub effect_index: Option<usize>,
    /// The ActionResult antecedent: the preceding instruction or resolution
    /// cost whose actual performance an outcome connector (`If you do`,
    /// `If they don't`, `When you do`) observes. Installed by the program
    /// parent around the connector only (CR 608.2c, 603.12).
    pub action_result: Option<ActionResultSlot>,
    /// A number the enclosing frame already read (`that number` in a later
    /// clause of the same frame); the arithmetic grammar reads it as a
    /// primary.
    pub number: Option<NumericExpression>,
    /// The object set the immediately preceding action of the program
    /// declared or produced (`those creatures`, `they`, `that token`). The
    /// program parent installs it from its earlier actions
    /// (`permanent_subject::prior_object_set`); it is never guessed.
    pub objects: Option<ObjectSetAntecedent>,
    /// The plural player set the immediately preceding action of the
    /// program declared or named (`Choose two target players.`, `each
    /// opponent loses 1 life`, `two target players each draw a card`, CR
    /// 115.1, 608.2c). A plural pronoun (`each of them`, `they each`) whose
    /// antecedent is this set is a distributive player performer, never an
    /// object subject (`recognize_object_set_reference` defers to it). The
    /// program parent publishes it (`publish_program_antecedents`).
    pub players: Option<PlayerSetAntecedent>,
    /// The population action immediately before the action being read, whose
    /// members' performance a counted player's relative restates (`for each
    /// opponent who drew a card this way`, CR 608.2c). The program parent
    /// publishes it (`publish_program_antecedents`).
    pub performance_producer: Option<super::PopulationPerformanceProducer>,
    /// The latest singular target of the program whose selector admits a
    /// player (`target player`, `target opponent`, `target player or
    /// planeswalker`). The program parent publishes it from its earlier
    /// actions (`publish_program_antecedents`); `that player` names it.
    pub player_target: Option<PlayerTargetAntecedent>,
    /// The one object the latest object-producing action of the program
    /// selected or moved on resolution (`sacrifices a creature of their
    /// choice`, `reveal the top card of your library`, CR 608.2c). The
    /// program parent publishes it (`publish_program_antecedents`); `that
    /// NOUN`, `its PROPERTY`, `that NOUN's PROPERTY` and `the VERBed NOUN's
    /// PROPERTY` resolve against it. A result that is no longer a
    /// battlefield permanent answers only reads of its last known
    /// information (CR 400.7, 608.2h); an operand reader refuses it.
    pub result_object: Option<ActionResultObject>,
    /// The latest singular target the program declared whose selector does
    /// not guarantee a battlefield permanent: a spell or ability on the
    /// stack (`counter target spell`) or `any target` (a creature, a player
    /// or a planeswalker, CR 115.4). Targets are declared as the spell is
    /// cast (CR 601.2c), so a condition may read it, even the condition that
    /// gates the declaring action; it is never a permanent operand. The
    /// program parent publishes it (`publish_program_antecedents`).
    pub declared_target: Option<DeclaredTargetAntecedent>,
    /// The recipient of the damage the latest action of the program dealt,
    /// as a later reference to it: the slot it declared, or the fixed or
    /// bound group it named. A replacing sentence's `deals N damage
    /// instead` restates that recipient (CR 608.2c); the program parent
    /// publishes it (`publish_program_antecedents`).
    pub restated_damage_recipient: Option<super::DamageRecipientNode>,
    /// The one target slot the program's latest damage action declared
    /// when that slot may be a player (`any target`, `target player or
    /// planeswalker`, CR 115.4). A preposed `If a player is dealt damage
    /// this way` proves that slot is a player in the branch it governs, so
    /// its `they` / `that player` names it (CR 608.2c). The program parent
    /// publishes it (`publish_program_antecedents`).
    pub damaged_target: Option<PlayerTargetAntecedent>,
    /// The amount of the damage the program's latest action deals, when that
    /// action is a damage action: a replacing sentence's `deals double that
    /// damage instead` restates it (CR 608.2c). The replaced action is not
    /// performed, so the restated amount is the same expression evaluated
    /// when the replacing action resolves. The program parent publishes it
    /// (`publish_program_antecedents`).
    pub restated_damage_amount: Option<NumericExpression>,
    /// The latest singular card target a card zone change of the program
    /// declared (`exile target creature card from your graveyard`, CR
    /// 115.1). It is no permanent: only a reader of the card's
    /// characteristics (`a copy of that card`, CR 707.2) names it. The
    /// program parent publishes it (`publish_program_antecedents`).
    pub card_target: Option<DeclaredTargetAntecedent>,
    /// Every target the program's actions declared and then VERBed
    /// (`Exile target creature`, `Return target creature card ... to your
    /// hand`, CR 608.2c): the producers a definite description (`the
    /// creature exiled this way`, `the card returned this way`) restates.
    /// The program parent publishes it (`publish_program_antecedents`).
    pub verbed_targets: Vec<super::VerbedTarget>,
    /// The player who could pay the cost of the latest `unless` frame of the
    /// program (CR 118.12): `that player` of a later sentence names that
    /// payer, whether the cost was paid or refused. The program parent
    /// publishes it (`publish_installed_unless_payer`).
    pub unless_payer: Option<UnlessPayerAntecedent>,
    /// Every singular permanent target slot the program declared so far, in
    /// declaration order (`Choose target creature you control and target
    /// creature you don't control.`). A definite description (`the
    /// creature you control`) names the one slot whose declared selector it
    /// describes (`resolve_definite_description`). The program parent
    /// publishes it (`publish_program_antecedents`).
    pub declared_objects: Vec<DeclaredTargetAntecedent>,
    /// Every singular permanent an earlier `choose` instruction of the
    /// program chose, in program order: a declared slot of `choose target
    /// creature` or the one object of a resolution choice (`choose a
    /// creature you control`, CR 608.2d). `the chosen NOUN` names the one
    /// whose selector has its nominal (`resolve_chosen_object`). The program
    /// parent publishes it (`publish_program_antecedents`).
    pub chosen_objects: Vec<DeclaredTargetAntecedent>,
    /// The operand being read belongs to an action whose player slot names
    /// a player other than the ability's controller (the player who loses
    /// life, draws, or is dealt the damage; each member of a population in
    /// turn): a distributive `they` / `that player` without another
    /// antecedent names that player (`each player loses 1 life for each
    /// creature they control`). Installed by the action parent around its
    /// operands only (`player_subject::with_acting_player`); the lowering
    /// binds it to the action's player slot.
    pub acting_player: bool,
    /// The one player other than the event's player and a declared player
    /// who performed the sentence a postposed definition closes (`enchanted
    /// player mills X cards, where X is the number of cards in their
    /// graveyard`): the nearest antecedent of `their` (CR 608.2c).
    /// Installed by the sentence parent around that definition only.
    pub sentence_player: Option<BoundPlayerReference>,
    /// A structural producer of the clause being read published `object`
    /// (a preposed condition's subject, a created trigger's event subject,
    /// the possessor of a performer subject): it is the nearest antecedent
    /// of that clause's pronoun, whatever the program's earlier lexical
    /// scope named (CR 608.2c). `None` for an antecedent derived from the
    /// program's own actions. Installed only by the producers of this
    /// module, around the clause they scope.
    pub object_producer: Option<ObjectProducer>,
    /// The one object that dealt the damage of the program's latest action,
    /// when that action is a damage action with a singular source (`This
    /// enchantment deals 2 damage to any target. If you're the monarch, it
    /// deals 7 damage instead.`, CR 120.3, 608.2c): the subject pronoun of a
    /// following damage clause names it when no other singular antecedent
    /// does. The program parent publishes it (`publish_program_antecedents`);
    /// only the damage-source reader consumes it.
    pub damage_source: Option<PermanentEffectReference>,
    /// The declared target that dealt the damage of the program's latest
    /// action, when it is that action's only declared permanent: its
    /// recipient is a player, `any other target` or another group that is
    /// no singular declared permanent (`Target creature you control deals
    /// damage equal to its power to any other target. Then sacrifice it.`,
    /// CR 120.3, 608.2c). The subject is the action's one permanent
    /// referent, so a bare pronoun of a later clause without a nearer
    /// antecedent names it. A recipient declared as a permanent competes
    /// with it and nothing is published. The program parent publishes it
    /// (`publish_program_antecedents`); `resolve_pronoun_antecedent` reads
    /// it last.
    pub declared_damage_source: Option<super::TargetBinding>,
    /// A later slot of a target list is being read (`target permanent you
    /// control and target permanent an opponent controls that shares a card
    /// type with it`). Its object anaphor names an earlier slot of the same
    /// declaration (CR 115.1, 601.2c), and the legality of a slot relative
    /// to another chosen target is not modeled while targets are chosen, so
    /// the anaphor is refused (`SIBLING_TARGET_ANCHOR`) rather than read
    /// against the source. Installed only by [`with_sibling_target_slot`].
    pub sibling_target_slot: bool,
    /// The zone the program's latest action moved the source itself to
    /// (`Exile Jace, then return him ...`, CR 400.7, 610.3): a later
    /// reference to the source names the card the same resolution moved.
    /// The program parent publishes it (`publish_program_antecedents`).
    pub source_relocation: Option<super::SourceZone>,
    /// The permanent the closed branch of a sentence conditional put onto
    /// the battlefield, with the card predicate the branch's condition
    /// proved of the moved card (`If it's a creature card, put it onto the
    /// battlefield. That creature gains haste`, CR 608.2c). It exists only
    /// if that branch was taken, so it is named only by a nominal the proven
    /// predicate implies, never by a pronoun. The program parent publishes
    /// it (`publish_installed_branch_moved_object`).
    pub branch_moved_object: Option<ObjectSubjectAntecedent>,
    /// How the ability's source is attached, read from its face (an Aura
    /// enchants, an Equipment equips; CR 301.5a, 303.4a): the one permanent
    /// `enchanted creature` / `equipped creature` names inside a query
    /// relation (`blocking enchanted creature`, `other than equipped
    /// creature`). `None` when the frame did not prove the source's role, so
    /// such a phrase keeps its failure.
    pub source_attachment: Option<AttachedObjectRole>,
}

/// The diagnostic of an object anaphor inside a later target slot of the
/// same target list (`with_sibling_target_slot`).
pub(in crate::oracle::canonical) const SIBLING_TARGET_ANCHOR: &str = "an object anaphor outside a later slot of the same target list; a slot relative to an earlier chosen target of the declaration is not supported (CR 601.2c)";

/// Reads a later slot of a target list with the sibling-slot marker
/// installed (`BindingEnvironment::sibling_target_slot`).
pub(in crate::oracle::canonical) fn with_sibling_target_slot<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.sibling_target_slot = true;
    with_installed_environment(cursor, environment, read)
}

/// The structural producer that published the singular object antecedent
/// of the clause being read (`BindingEnvironment::object_producer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ObjectProducer {
    /// `If this creature is a Spirit, it becomes ...`: the one object every
    /// atom of a preposed sentence condition is about.
    PreposedCondition,
    /// `Whenever a creature attacks this turn, it gains ...`: the subject of
    /// the event of a trigger an effect created (CR 603.7c-e).
    CreatedTriggerEvent,
    /// `Its owner shuffles it into their library`: the object a performer
    /// subject's genitive names (CR 108.3, 109.4).
    PerformerPossessor,
    /// `If this Equipment is a creature and equipped creature is a Warrior,
    /// it ...`: the preposed condition names several objects, so it
    /// publishes no antecedent; a pronoun without another one reports the
    /// competition (`COMPETING_CONDITION_ANTECEDENTS`).
    CompetingConditionSubjects,
    /// `If this spell was kicked, it deals 2 damage ...`: a preposed cast
    /// fact or cast choice names the resolving spell, the nearest
    /// antecedent of a bare pronoun of the clause it gates (CR 608.2c), and
    /// the spell is what deals the damage (CR 120.3). A nominal anaphor
    /// (`that creature`, `that card`) still names the program's earlier
    /// object of that noun: the spell satisfies no such nominal, so this
    /// producer never replaces the singular object antecedent.
    CastFactSpell(super::LocalObjectReference),
    /// `For each creature you control, create a token that's a copy of that
    /// creature.`: the loop variable of a collection iteration, the nearest
    /// singular antecedent of its body (CR 608.2c), registered with the
    /// iterated query as its selector (`install_collection_member`).
    IterationMember,
}

/// The payer of an `unless` frame as a later reference to that player: the
/// first action the frame guards (a player declared after it is nearer) and
/// the player reference the payer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct UnlessPayerAntecedent {
    pub first_effect: usize,
    pub payer: BoundPlayerReference,
}

/// A singular declared target that need not be a battlefield permanent: the
/// slot it binds and the selector that declared it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DeclaredTargetAntecedent {
    pub binding: super::TargetBinding,
    pub selector: TargetSelector,
}

/// The one object an earlier action of the same program selected or moved
/// on resolution (CR 608.2c): the action that produced it, the selector its
/// own selection guarantees (a nominal anaphor must follow from it), the
/// number it stated, and the verb a participle (`the sacrificed creature`)
/// restates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActionResultObject {
    pub reference: super::ActionResultReference,
    pub selector: TargetSelector,
    pub number: GrammaticalNumber,
    /// The producing verb (`sacrificed`, `discarded`, `revealed`, `milled`,
    /// `exiled`), when the action is one of those; a move without such a
    /// verb (`put the top card of your library into your graveyard`) has
    /// none.
    pub verb: Option<super::ActionResultVerb>,
}

impl ActionResultObject {
    /// The reference a reader of this result returns.
    pub(in crate::oracle::canonical) fn permanent_reference(&self) -> PermanentEffectReference {
        PermanentEffectReference::ActionResult(self.reference)
    }

    /// A singular nominal anaphor names the result when the producer's
    /// selector guarantees the nominal.
    fn names(&self, nominals: &[TargetNominal]) -> bool {
        self.number == GrammaticalNumber::Singular
            && selector_names_nominals(&self.selector, nominals)
    }
}

/// The operand diagnostic of a reference to an action result that left the
/// battlefield or is a card (CR 400.7): only its last known information is
/// readable (CR 608.2h).
pub(in crate::oracle::canonical) const DEPARTED_ACTION_RESULT_OPERAND: &str = "a battlefield permanent for the anaphor; the object the earlier action selected or moved is not a permanent any more (CR 400.7), only its last known information is readable";

/// A singular declared target that may be a player (CR 115.1): `that
/// player` names the player it is; when its selector also admits
/// permanents, `that player or that NOUN's controller` names the player it
/// is or the controller of the permanent it is (CR 109.4). Both are the one
/// controller relation of the declared object, which the runtime reads as
/// the player itself for a player target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerTargetAntecedent {
    pub binding: super::TargetBinding,
    pub selector: TargetSelector,
}

/// The one producer contract of the program's lexical antecedents: the
/// program parent builds the environment of the action it reads next and
/// hands the actions read so far; this publishes every antecedent derived
/// from them that the parent does not track itself. The parent owns the
/// sentence boundaries; nothing here reads tokens.
pub(in crate::oracle::canonical) fn publish_program_antecedents(
    mut environment: BindingEnvironment,
    effects: &[super::LocalEffectNode],
) -> BindingEnvironment {
    environment.player_target = program_player_target(effects);
    environment.players = program_player_set(effects);
    environment.performance_producer = super::population_performance_producer(effects);
    environment.result_object = super::permanent_subject::program_action_result(effects);
    environment.declared_target = program_declared_target(effects);
    environment.restated_damage_recipient = restated_damage_recipient(effects);
    environment.damaged_target = program_damaged_target(effects);
    environment.restated_damage_amount = match effects.last() {
        Some(super::LocalEffectNode::DealDamage(damage)) => Some(damage.amount.clone()),
        _ => None,
    };
    environment.card_target = program_card_target(effects);
    environment.verbed_targets = super::program_verbed_targets(effects);
    // The targets earlier steps declared come first (CR 601.2c); the keys
    // of the two spaces never collide.
    environment.declared_objects = environment
        .frame
        .inherited_step_targets
        .iter()
        .filter(|declared| {
            super::permanent_subject::selector_guarantees_permanent(&declared.selector)
        })
        .cloned()
        .chain(program_declared_objects(effects))
        .collect();
    environment.chosen_objects = program_chosen_objects(effects);
    environment.damage_source = latest_damage_source(effects);
    environment.declared_damage_source = sole_declared_damage_source(effects);
    environment.source_relocation = latest_source_relocation(effects);
    retype_moved_object(&mut environment, effects);
    // The tokens an earlier program step created stay the object set of
    // this step while every action of it so far acted on them (`That token
    // gains haste. Sacrifice it ...`, CR 608.2c).
    if environment.objects.is_none()
        && let Some(inherited) = environment.frame.inherited_created_tokens.as_ref()
    {
        environment.objects =
            super::permanent_subject::prior_object_set_from(effects, Some(inherited));
    }
    environment
}

/// The zone the program's latest action moved the source itself to
/// (`BindingEnvironment::source_relocation`): a `MoveSource` of the source
/// (`exile Jace`). Any other latest action publishes nothing.
fn latest_source_relocation(effects: &[super::LocalEffectNode]) -> Option<super::SourceZone> {
    match effects.last()? {
        super::LocalEffectNode::MoveSource(movement)
            if movement.source == super::LocalObjectReference::SourceSelf =>
        {
            Some(movement.to)
        }
        _ => None,
    }
}

/// Every producer kind the program's lexical scope currently publishes, in
/// a fixed order: the public registry view numeric and condition readers
/// dispatch on instead of probing each field (`that NOUN`, `that player`,
/// `it`). A kind is listed only when its antecedent exists.
pub(in crate::oracle::canonical) fn published_producer_kinds(
    environment: &BindingEnvironment,
) -> Vec<AntecedentKind> {
    let mut kinds = Vec::new();
    if environment.object.is_some() {
        kinds.push(AntecedentKind::Object);
    }
    if environment.result_object.is_some() {
        kinds.push(AntecedentKind::ActionResultObject);
    }
    if environment.objects.is_some() {
        kinds.push(AntecedentKind::ObjectSet);
    }
    if environment.declared_target.is_some() || environment.card_target.is_some() {
        kinds.push(AntecedentKind::DeclaredNonPermanentTarget);
    }
    if environment.player_target.is_some()
        || environment.player.is_some()
        || environment.unless_payer.is_some()
    {
        kinds.push(AntecedentKind::Player);
    }
    if environment.players.is_some() {
        kinds.push(AntecedentKind::PlayerSet);
    }
    if environment.source_relocation.is_some() {
        kinds.push(AntecedentKind::RelocatedSource);
    }
    kinds
}

/// The kind of one antecedent a lexical producer published
/// (`published_producer_kinds`): what a reader that names it must denote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AntecedentKind {
    /// A singular object (`it`, `that creature`).
    Object,
    /// The one object an action selected or moved on resolution.
    ActionResultObject,
    /// A plural object set (`they`, `those creatures`).
    ObjectSet,
    /// A declared target that is not guaranteed to be a permanent.
    DeclaredNonPermanentTarget,
    /// A singular player (`that player`, `they`).
    Player,
    /// A plural player set (`each of them`).
    PlayerSet,
    /// The source, moved by the latest action of the program.
    RelocatedSource,
}

impl AntecedentKind {
    /// Whether this kind names a player rather than an object.
    pub(in crate::oracle::canonical) fn is_player(self) -> bool {
        matches!(self, Self::Player | Self::PlayerSet)
    }
}

/// The declared damage source of the program's latest action when it is
/// that action's only declared permanent
/// (`BindingEnvironment::declared_damage_source`): exactly one target slot
/// for the source, and a recipient that declares or names no singular
/// permanent of its own (a player, a player population, `any other
/// target`, the permanents of a collection). A recipient slot whose
/// selector guarantees a permanent, or a bound object, competes with the
/// source as the pronoun's referent and publishes nothing.
fn sole_declared_damage_source(effects: &[super::LocalEffectNode]) -> Option<super::TargetBinding> {
    let (effect_index, super::LocalEffectNode::DealDamage(damage)) =
        effects.iter().enumerate().last()?
    else {
        return None;
    };
    let super::PermanentOperandNode::Targets(targets) = &damage.source else {
        return None;
    };
    let [slot] = targets.slots.as_slice() else {
        return None;
    };
    if slot.cardinality != super::TargetCardinality::EXACTLY_ONE
        || !super::permanent_subject::selector_guarantees_permanent(&slot.selector)
    {
        return None;
    }
    fn competes(recipient: &super::DamageRecipientNode) -> bool {
        match recipient {
            super::DamageRecipientNode::Targets(targets)
            | super::DamageRecipientNode::Divided(super::DividedDamageNode { targets, .. }) => {
                targets.slots.iter().any(|slot| {
                    super::permanent_subject::selector_guarantees_permanent(&slot.selector)
                })
            }
            super::DamageRecipientNode::BoundObject(_)
            | super::DamageRecipientNode::AttackedRecipient(_) => true,
            super::DamageRecipientNode::All(groups) => groups.iter().any(competes),
            super::DamageRecipientNode::Player(_)
            | super::DamageRecipientNode::PlayerSet(_)
            | super::DamageRecipientNode::Population(_)
            | super::DamageRecipientNode::EachPermanent(_)
            | super::DamageRecipientNode::BoundPlayer(_) => false,
        }
    }
    (!competes(&damage.recipient)).then_some(super::TargetBinding {
        effect_index,
        slot_index: 0,
    })
}

/// The singular object that dealt the damage of the program's latest
/// action (`BindingEnvironment::damage_source`): the named source, a bound
/// object, or the one target slot the action declared for its source (the
/// lowering binds a targeted source first). Any other latest action, or a
/// source of several objects, publishes nothing.
fn latest_damage_source(effects: &[super::LocalEffectNode]) -> Option<PermanentEffectReference> {
    let (effect_index, super::LocalEffectNode::DealDamage(damage)) =
        effects.iter().enumerate().last()?
    else {
        return None;
    };
    match &damage.source {
        super::PermanentOperandNode::Reference(source) => {
            Some(PermanentEffectReference::Source(*source))
        }
        super::PermanentOperandNode::BoundReference(reference)
            if singular_reference(*reference) =>
        {
            Some(*reference)
        }
        super::PermanentOperandNode::Targets(targets)
            if matches!(
                targets.slots.as_slice(),
                [slot] if slot.cardinality == super::TargetCardinality::EXACTLY_ONE
            ) =>
        {
            Some(PermanentEffectReference::Target(super::TargetBinding {
                effect_index,
                slot_index: 0,
            }))
        }
        _ => None,
    }
}

/// The width of the slot space a `you may` sentence's own declarations are
/// published in (`optional_sentence_target_binding`): an action index and a
/// slot index of the sentence each fit in it.
const OPTIONAL_SENTENCE_SLOT_WIDTH: usize = 1 << 8;

/// Whether `binding` is a declaration of one of the `effect_count` actions
/// of a `you may` sentence the enclosing sequence can publish
/// (`optional_sentence_target_binding`).
pub(in crate::oracle::canonical) fn optional_sentence_declaration(
    binding: super::TargetBinding,
    effect_count: usize,
) -> bool {
    binding.effect_index < effect_count.min(OPTIONAL_SENTENCE_SLOT_WIDTH)
        && binding.slot_index < OPTIONAL_SENTENCE_SLOT_WIDTH
}

/// The binding under which the enclosing sequence names the target slot
/// `inner` that its `you may` sentence at `effect_index` declared (CR
/// 601.2c: the sentence's targets are declared with the enclosing ability,
/// whether or not the player performs it). The sentence declares nothing
/// at the enclosing level, so its slot space holds every slot it declared,
/// keyed by the sentence's own action and slot.
pub(in crate::oracle::canonical) fn optional_sentence_target_binding(
    effect_index: usize,
    inner: super::TargetBinding,
) -> super::TargetBinding {
    super::TargetBinding {
        effect_index,
        slot_index: inner.effect_index * OPTIONAL_SENTENCE_SLOT_WIDTH + inner.slot_index,
    }
}

/// The index space of the singular permanent targets earlier independent
/// steps of a program declared (`FrameBindings::inherited_step_targets`):
/// the `n`th such declaration of the program is keyed
/// `STEP_TARGET_OFFSET + n`, disjoint from every action index of a step
/// and below the outcome producer space (`PRIOR_STEP_RESULT_OFFSET`).
const STEP_TARGET_OFFSET: usize = 1 << 18;

/// The binding of the `ordinal`th target an earlier program step declared.
pub(in crate::oracle::canonical) fn step_target_binding(ordinal: usize) -> super::TargetBinding {
    super::TargetBinding {
        effect_index: STEP_TARGET_OFFSET + ordinal,
        slot_index: 0,
    }
}

/// The singular permanent targets an independent program step declared, in
/// declaration order, under the step's own bindings: those of a plain
/// sentence group and of an optional one (`You may untap target
/// creature.`), then the stack object that step leaves on the stack
/// (`stack_target_left_on_stack`). Any other step publishes none, so a
/// later reference to its targets keeps its diagnostic.
pub(in crate::oracle::canonical) fn program_step_declared_objects(
    step: &super::EffectProgramNode,
) -> Vec<DeclaredTargetAntecedent> {
    let sequence = match step {
        super::EffectProgramNode::Sequence(sequence) => sequence,
        super::EffectProgramNode::Optional { body, .. } => match body.as_ref() {
            super::EffectProgramNode::Sequence(sequence) => sequence,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let mut declared = program_declared_objects(&sequence.effects);
    declared.extend(stack_target_left_on_stack(&sequence.effects));
    declared
}

/// The one stack object `effects` declared, when the action that declared
/// it is a reassignment of its targets or a copy of it: the object is still
/// on the stack afterwards, whether or not an optional action was performed
/// (CR 115.7, 707.10). `You may choose new targets for target instant or
/// sorcery spell. Then copy that spell.` A counter may have removed it.
fn stack_target_left_on_stack(
    effects: &[super::LocalEffectNode],
) -> Option<DeclaredTargetAntecedent> {
    program_declared_target(effects).filter(|declared| {
        matches!(
            effects.get(declared.binding.effect_index),
            Some(super::LocalEffectNode::Retarget(_) | super::LocalEffectNode::CopyStackObject(_))
        )
    })
}

/// The stack object the latest earlier step of the program declared and
/// left on the stack (`stack_target_left_on_stack`): the antecedent of
/// `that spell [or ability]` when the step being read declared none (CR
/// 601.2c, 608.2c).
pub(in crate::oracle::canonical) fn step_stack_target(
    environment: &BindingEnvironment,
) -> Option<&DeclaredTargetAntecedent> {
    environment
        .frame
        .inherited_step_targets
        .iter()
        .rev()
        .find(|declared| super::stack_domain_selector_supported(&declared.selector))
}

/// Every exactly-one permanent target slot the actions read so far declared,
/// with the binding the lowering records it under (CR 115.1, 601.2c). A
/// `you may` sentence's own declarations are the enclosing sequence's too
/// (`optional_sentence_target_binding`).
fn program_declared_objects(effects: &[super::LocalEffectNode]) -> Vec<DeclaredTargetAntecedent> {
    let mut declared = Vec::new();
    for (effect_index, effect) in effects.iter().enumerate() {
        if let super::LocalEffectNode::OptionalSequence(body) = effect {
            declared.extend(
                program_declared_objects(&body.effects)
                    .into_iter()
                    .filter(|nested| {
                        optional_sentence_declaration(nested.binding, body.effects.len())
                    })
                    .map(|nested| DeclaredTargetAntecedent {
                        binding: optional_sentence_target_binding(effect_index, nested.binding),
                        selector: nested.selector,
                    }),
            );
            continue;
        }
        let Some(targets) = super::permanent_subject::declared_target_list(effect) else {
            continue;
        };
        for (slot_index, slot) in targets.slots.iter().enumerate() {
            if slot.cardinality.maximum == 1
                && super::permanent_subject::selector_guarantees_permanent(&slot.selector)
            {
                declared.push(DeclaredTargetAntecedent {
                    binding: super::TargetBinding {
                        effect_index,
                        slot_index,
                    },
                    selector: slot.selector.clone(),
                });
            }
        }
    }
    declared
}

/// Every singular permanent the program's `choose` instructions chose so
/// far (`BindingEnvironment::chosen_objects`): each exactly-one permanent
/// slot `choose target ...` declared, under the binding the lowering
/// records it with, and the one object of a singular resolution choice
/// (`resolution_choice_subject`), under its choice binding.
fn program_chosen_objects(effects: &[super::LocalEffectNode]) -> Vec<DeclaredTargetAntecedent> {
    let mut chosen = Vec::new();
    for (effect_index, effect) in effects.iter().enumerate() {
        if let super::LocalEffectNode::Choose(choose) = effect
            && let Some(targets) = choose.permanent_targets()
        {
            for (slot_index, slot) in targets.slots.iter().enumerate() {
                if slot.cardinality.maximum == 1
                    && super::permanent_subject::selector_guarantees_permanent(&slot.selector)
                {
                    chosen.push(DeclaredTargetAntecedent {
                        binding: super::TargetBinding {
                            effect_index,
                            slot_index,
                        },
                        selector: slot.selector.clone(),
                    });
                }
            }
            continue;
        }
        if let Some(PermanentEffectReference::Target(binding)) =
            super::resolution_choice_subject(effect, effect_index)
            && let Some(selector) = super::resolution_choice_selector(effect, binding.slot_index)
        {
            chosen.push(DeclaredTargetAntecedent {
                binding,
                selector: selector.clone(),
            });
        }
    }
    chosen
}

/// The latest card zone change of the program that declared card targets,
/// when it declared exactly one card (`exile target creature card from your
/// graveyard`): the card a later characteristic reader (`a copy of that
/// card`) names (CR 115.1, 608.2c). A nearer declaration of several cards
/// ends the antecedent; the lowering binds the singular slot under the same
/// key (`card_target_bindings`).
fn program_card_target(effects: &[super::LocalEffectNode]) -> Option<DeclaredTargetAntecedent> {
    for (effect_index, effect) in effects.iter().enumerate().rev() {
        if let Some((exactly_one, predicate)) = declared_card_target(effect) {
            return exactly_one.then(|| DeclaredTargetAntecedent {
                binding: super::TargetBinding {
                    effect_index,
                    slot_index: 0,
                },
                selector: TargetSelector::Object(predicate.clone()),
            });
        }
    }
    None
}

/// The card targets one card zone change declares, whether the historical
/// targeted node or the shared card action carries them (`exile target
/// creature card with mana value 3 or less from your graveyard`, CR 115.1):
/// whether it declared exactly one card, and the card predicate. Both
/// lowerings record a singular declaration under the action's first slot
/// (`card_target_bindings`).
pub(in crate::oracle::canonical) fn declared_card_target(
    effect: &super::LocalEffectNode,
) -> Option<(bool, &ObjectPredicate)> {
    match effect {
        super::LocalEffectNode::TargetCardZoneChange(change) => Some((
            change.cardinality == super::ExpressedTargetCardinality::EXACTLY_ONE,
            &change.predicate,
        )),
        super::LocalEffectNode::CardAction(super::CardActionNode::Move {
            cards: super::CardOperandNode::Targets(target),
            ..
        }) => Some((
            !target.unbounded
                && target.cardinality == super::ExpressedTargetCardinality::EXACTLY_ONE,
            &target.predicate,
        )),
        // `choose target card in a graveyard` declares the card without
        // moving it; its readers name the declared target the same way.
        super::LocalEffectNode::CardAction(super::CardActionNode::ChooseTargetCards(target)) => {
            Some((
                !target.unbounded
                    && target.cardinality == super::ExpressedTargetCardinality::EXACTLY_ONE,
                &target.predicate,
            ))
        }
        _ => None,
    }
}

/// Publishes the payer of the latest `unless` frame of the program on the
/// environment the program parent installed for the action it reads next
/// (CR 118.12). The parent owns the frames; nothing here reads tokens.
pub(in crate::oracle::canonical) fn publish_installed_unless_payer(
    cursor: &mut OracleTokenCursor<'_>,
    frames: &[super::UnlessFrameNode],
) {
    let mut environment = installed_binding_environment(cursor);
    environment.unless_payer = frames.last().and_then(unless_payer_antecedent);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// Publishes the permanent the just-closed branch of a sentence conditional
/// put onto the battlefield (`BindingEnvironment::branch_moved_object`).
/// The program parent calls it with its flat action list and conditionals.
pub(in crate::oracle::canonical) fn publish_installed_branch_moved_object(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[super::LocalEffectNode],
    conditionals: &[super::SentenceConditionalNode],
) {
    let mut environment = installed_binding_environment(cursor);
    environment.branch_moved_object = branch_moved_object(effects, conditionals);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// The permanent the latest action of the program put onto the battlefield
/// when that action closes the `If` or `Otherwise` branch of a conditional
/// whose condition is one predicate over the focused card the move took:
/// the then-branch proves the predicate, the else-branch its negation's
/// operand (`If it isn't a creature card, ... Otherwise, put that card onto
/// the battlefield`). Any other shape publishes nothing.
fn branch_moved_object(
    effects: &[super::LocalEffectNode],
    conditionals: &[super::SentenceConditionalNode],
) -> Option<ObjectSubjectAntecedent> {
    let last = effects.len().checked_sub(1)?;
    let effect = &effects[last];
    let declared = super::permanent_subject::moved_onto_battlefield_selector(effect)?;
    // The move names the card the condition tested: the focused card of the
    // program's collection scope, by reference (`it`, `that card`), or the
    // card an earlier action of the program revealed or selected.
    if !matches!(
        moved_card_operand(effect),
        Some(
            super::CardOperandNode::Reference(_)
                | super::CardOperandNode::ObjectAntecedent {
                    object: PermanentEffectReference::ActionResult(_),
                    ..
                }
        )
    ) {
        return None;
    }
    let (conditional, proven) = conditionals.iter().rev().find_map(|conditional| {
        if conditional.then_first <= last && last < conditional.then_end {
            (conditional.then_end == effects.len() && conditional.otherwise_end().is_none())
                .then_some((conditional, true))
        } else if conditional.otherwise_end() == Some(effects.len()) && conditional.then_end <= last
        {
            Some((conditional, false))
        } else {
            None
        }
    })?;
    let predicate = branch_proven_focus_predicate(&conditional.condition, proven)?;
    Some(ObjectSubjectAntecedent {
        reference: PermanentEffectReference::Observed(
            TypedObservedEventObject::MovedOntoBattlefield,
        ),
        selector: Some(declared.unwrap_or(TargetSelector::Object(predicate))),
    })
}

/// The card predicate a branch proves of the focused card: the condition's
/// one `ObjectSatisfies` atom over that card when the branch is taken on
/// truth, the operand of its negation when taken on falsity. A compound
/// condition proves no single predicate here.
fn branch_proven_focus_predicate(
    condition: &super::ConditionNode,
    proven: bool,
) -> Option<ObjectPredicate> {
    match condition {
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node))
            if proven && node.object == super::ConditionObjectReference::CardFocus =>
        {
            Some(node.predicate.clone())
        }
        // `If it isn't a creature card, ... Otherwise, ...`: the negation is
        // the atom's own predicate; the else-branch proves its operand.
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node))
            if !proven && node.object == super::ConditionObjectReference::CardFocus =>
        {
            match &node.predicate {
                ObjectPredicate::Not(inner) => Some(inner.as_ref().clone()),
                _ => None,
            }
        }
        super::BooleanConditionNode::Not(inner) => branch_proven_focus_predicate(inner, !proven),
        _ => None,
    }
}

/// The one player a payment frame names as its payer: the controller of the
/// guarded action's declared target, or a declared player. The ability's
/// controller is `you`, never `that player`; a population has no single
/// payer.
fn unless_payer_antecedent(frame: &super::UnlessFrameNode) -> Option<UnlessPayerAntecedent> {
    let (super::UnlessClauseNode::Payment { payer, .. }
    | super::UnlessClauseNode::CausedDamage { payer, .. }) = &frame.clause
    else {
        return None;
    };
    let payer = match payer {
        super::UnlessPayerNode::ControllerOf(binding) => BoundPlayerReference::ObjectRelation {
            relation: ObjectPlayerRelation::Controller,
            object: PermanentEffectReference::Target(*binding),
        },
        super::UnlessPayerNode::BoundPlayer(binding) => {
            BoundPlayerReference::Bound(PlayerBinding(binding.effect_index))
        }
        // The member of a `For each PLAYER` frame is no antecedent once the
        // frame closes: each pass bound a different player (CR 608.2c).
        super::UnlessPayerNode::Bound(BoundPlayerReference::ActingPlayer) => return None,
        super::UnlessPayerNode::Bound(reference) => *reference,
        super::UnlessPayerNode::Controller
        | super::UnlessPayerNode::QuantifiedPlayer
        | super::UnlessPayerNode::AnyOf(_)
        | super::UnlessPayerNode::Performer
        | super::UnlessPayerNode::ActingPlayer
        | super::UnlessPayerNode::EventStackObjectController => {
            return None;
        }
    };
    Some(UnlessPayerAntecedent {
        first_effect: frame.first_effect,
        payer,
    })
}

/// Zone-crossing retyping (CR 400.7): the permanent a move put onto the
/// battlefield is a new object, but the object it was is the one the move
/// named, so its nominal follows from what that object was declared or
/// recorded as. When the move restates no card predicate (`return it to the
/// battlefield`, `put that card onto the battlefield`), the selector is the
/// one of the object the moved pronoun named: a declared target's slot,
/// the event's object (the card a dying creature became, read only when the
/// move is the program's first action, so no observed card is nearer), or
/// the one object an earlier action selected. Anything else stays without a
/// selector and a nominal anaphor of it keeps its committed diagnostic.
fn retype_moved_object(environment: &mut BindingEnvironment, effects: &[super::LocalEffectNode]) {
    let moved = PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield);
    let Some(object) = environment
        .object
        .as_mut()
        .filter(|object| object.reference == moved && object.selector.is_none())
    else {
        return;
    };
    let Some((move_index, operand)) =
        effects
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, effect)| {
                super::permanent_subject::moved_onto_battlefield_selector(effect)
                    .map(|_| (index, moved_card_operand(effect)))
            })
    else {
        // No move of this sequence: the permanent an earlier program step
        // put onto the battlefield, with the selector that step published.
        object.selector = environment.frame.inherited_moved_selector.clone();
        return;
    };
    object.selector = match operand {
        Some(super::CardOperandNode::ObjectAntecedent {
            object: PermanentEffectReference::Target(binding),
            ..
        }) => effects
            .get(binding.effect_index)
            .and_then(|effect| {
                super::permanent_subject::target_slot_selector(effect, binding.slot_index)
            })
            .cloned(),
        Some(super::CardOperandNode::ObjectAntecedent {
            object: PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent),
            ..
        }) => environment
            .frame
            .event_object
            .as_ref()
            .map(|slot| TargetSelector::Object(slot.predicate.clone())),
        Some(super::CardOperandNode::ObjectAntecedent {
            object: PermanentEffectReference::ActionResult(result),
            ..
        }) => effects.get(result.effect_index).and_then(|effect| {
            super::permanent_subject::action_result_object(effect, result.effect_index)
                .map(|produced| produced.selector)
        }),
        // `return it to the battlefield` in a frame whose event put its
        // object into a public zone: the card the event's object became.
        Some(super::CardOperandNode::Reference(super::CardCollectionReferenceNode::Selected))
            if move_index == 0 && environment.frame.event_card.is_some() =>
        {
            environment
                .frame
                .event_object
                .as_ref()
                .filter(|slot| slot.departed)
                .map(|slot| TargetSelector::Object(slot.predicate.clone()))
        }
        _ => None,
    };
}

/// Branch inheritance across independent program steps (CR 608.2c, 400.7):
/// the context a following step of `previous` is read with. When the last
/// written sentence of `previous` ends by putting one card onto the
/// battlefield with an ordinary card move (`You may put a creature card from
/// your hand onto the battlefield.`), the following steps start with that
/// permanent as their singular antecedent (`That creature gains haste.`),
/// with the move's card selector. Such a move always binds the moved
/// permanent program-wide, so a following step reads the same binding; when
/// an optional move was declined the binding names no object and the
/// following action on it does nothing. Every other antecedent (a declared
/// target, an action result) is bound per sentence group and is not
/// inherited: the program parent keeps its committed diagnostic.
///
/// The program parent calls it once per following step group, e.g. in
/// `effect_program::complete_outcome_block`:
/// `let context = &super::inherit_program_step_antecedents(context, &block);`
pub(in crate::oracle::canonical) fn inherit_program_step_antecedents(
    context: &EffectRecognitionContext,
    previous: &super::EffectProgramNode,
) -> EffectRecognitionContext {
    let mut context = context.clone();
    let base = context.frame.inherited_step_targets.len();
    context.frame.inherited_step_targets.extend(
        program_step_declared_objects(previous)
            .into_iter()
            .enumerate()
            .map(|(index, declared)| DeclaredTargetAntecedent {
                binding: step_target_binding(base + index),
                selector: declared.selector,
            }),
    );
    let context = &context;
    let sequence = match previous {
        super::EffectProgramNode::Sequence(sequence) => sequence,
        super::EffectProgramNode::Optional { body, .. } => match body.as_ref() {
            super::EffectProgramNode::Sequence(sequence) => sequence,
            _ => return context.clone(),
        },
        // `You may pay {2}. If you do, create a token. That token gains
        // haste.`: only the tokens the outcome body created are inherited
        // (CR 111.1, 608.2c); a complementary branch would leave two
        // candidate producers, so it publishes nothing. A reflexive body
        // resolves later as its own ability (CR 603.12): a following step
        // of this resolution never sees what it creates.
        super::EffectProgramNode::Outcome {
            body,
            otherwise: None,
            outcome: PerformanceOutcome::Performed | PerformanceOutcome::Declined,
            ..
        } => {
            let mut inherited = context.clone();
            if let super::EffectProgramNode::Sequence(sequence) = body.as_ref() {
                // `If you do, return a creature card ... to the battlefield.
                // It gains haste.`: the card an ordinary move put onto the
                // battlefield is bound program-wide, as for an independent
                // step (CR 400.7); a declined outcome binds no object and
                // the following action on it does nothing.
                if sequence
                    .effects
                    .last()
                    .and_then(always_bound_battlefield_entry)
                    .is_some()
                {
                    inherited = inherit_sequence_antecedents(&inherited, sequence);
                }
                inherit_created_tokens(&mut inherited, sequence);
            }
            return inherited;
        }
        _ => return context.clone(),
    };
    let mut inherited = inherit_sequence_antecedents(context, sequence);
    inherit_created_tokens(&mut inherited, sequence);
    inherited
}

/// The created-token inheritance of a following program step (CR 111.1,
/// 608.2c): when the last action of `sequence` created tokens, or acted on
/// the tokens it created, those tokens are the following step's object set
/// (`That token gains haste`, `Sacrifice them ...`), and one created token
/// is also its singular permanent subject (`It gains haste`). The lowering
/// binds the producing creation (`bind_created_token_readers`).
fn inherit_created_tokens(
    inherited: &mut EffectRecognitionContext,
    sequence: &super::EffectSequenceNode,
) {
    let created = PermanentEffectReference::Observed(TypedObservedEventObject::CreatedTokens);
    let Some(set) = super::permanent_subject::prior_object_set_from(
        &sequence.effects,
        inherited.frame.inherited_created_tokens.as_ref(),
    )
    .filter(|set| set.denotes == ObjectSetDenotation::Bound(created))
    // Several written token bodies are several creations; a following step
    // binds one creation only, so it inherits none of them.
    .filter(|_| {
        !matches!(
            sequence.effects.last(),
            Some(super::LocalEffectNode::CreateExplicitTokens(node)) if !node.additional.is_empty()
        )
    }) else {
        inherited.frame.inherited_created_tokens = None;
        return;
    };
    if set.number == GrammaticalNumber::Singular {
        inherited.permanent_subject_scope = PermanentSubjectScope::Local(Some(created));
        inherited.permanent_subject_selector = set.selector.clone();
    }
    inherited.frame.inherited_created_tokens = Some(set);
}

/// The same inheritance from one producing sentence: the body of an
/// outcome (`you may return target creature card ... to the battlefield. If
/// you do, it gains haste.`) is read with the permanent its producer put
/// onto the battlefield. The program parent calls it with the producer's
/// sequence, e.g. in `effect_program::recognize_optional_action_block`:
/// `let context = &super::inherit_sequence_antecedents(context, &action);`
/// before reading the outcome body.
pub(in crate::oracle::canonical) fn inherit_sequence_antecedents(
    context: &EffectRecognitionContext,
    sequence: &super::EffectSequenceNode,
) -> EffectRecognitionContext {
    let mut inherited = context.clone();
    let Some(last) = sequence.effects.last() else {
        return inherited;
    };
    // `exile target creature. If you do, return that card ...`: the body's
    // pronoun names the card the exile produced (CR 400.7, 608.2c), read
    // from the producer's observed exile collection; the enclosing
    // ability's subject (`When this creature enters`) is no antecedent of it.
    // A payment names no object (CR 118.1): after `exile target creature.
    // ... you may pay {3}{B}.` the exile is still the latest object action.
    let object_action = sequence
        .effects
        .iter()
        .rev()
        .find(|effect| !super::is_payment_instruction(effect))
        .unwrap_or(last);
    if exiles_another_object(object_action) {
        inherited.permanent_subject_scope = PermanentSubjectScope::Local(None);
        inherited.permanent_subject_selector = None;
        return inherited;
    }
    let Some(selector) = always_bound_battlefield_entry(last) else {
        // `you may have that player gain control of equipped creature. If
        // you do, untap it.`: a permanent the producer named without a
        // declaration or a position of its own (the source, the attached
        // permanent) is the same object in the outcome body (CR 608.2c).
        if let PermanentSubjectScope::Local(Some(
            reference @ (PermanentEffectReference::Source(_)
            | PermanentEffectReference::Attached(_)),
        )) = super::permanent_subject::permanent_subject_after_effect(
            last,
            sequence.effects.len() - 1,
            context.permanent_subject_scope,
        ) {
            inherited.permanent_subject_scope = PermanentSubjectScope::Local(Some(reference));
            inherited.permanent_subject_selector = None;
        }
        return inherited;
    };
    inherited.permanent_subject_scope = PermanentSubjectScope::Local(Some(
        PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield),
    ));
    inherited.permanent_subject_selector = selector.clone();
    inherited.frame.inherited_moved_selector = selector;
    inherited
}

/// The ability's own source when the producing sentence of a reflexive
/// outcome sacrificed it as its last action (`you may sacrifice this
/// enchantment. When you do, it deals 7 damage to any target`, CR 603.12):
/// the reflexive ability's source is that object, and its pronoun names it,
/// read as last known information (CR 608.2h). An optional block is read
/// through. Any other producer names no source subject here.
fn reflexive_sacrificed_source(
    effects: &[super::LocalEffectNode],
) -> Option<PermanentEffectReference> {
    match effects.last()? {
        super::LocalEffectNode::Sacrifice(super::SacrificeEffectNode::Source(node)) => {
            Some(PermanentEffectReference::Source(node.source))
        }
        super::LocalEffectNode::OptionalSequence(body) => {
            reflexive_sacrificed_source(&body.effects)
        }
        _ => None,
    }
}

/// The context of a reflexive outcome body (`When you do, ...`, CR 603.12)
/// with the subject its producing sentence leaves for it: the source the
/// producer sacrificed (`reflexive_sacrificed_source`), or the source or
/// attached permanent its last action named in place (`you may tap this
/// creature. When you do, it deals ...`). A reflexive ability shares no
/// other binding of its producer: a declared target, an action result or a
/// moved permanent stays the producer's (CR 603.12), and the program
/// parent keeps its own diagnostic for them.
pub(in crate::oracle::canonical) fn inherit_reflexive_source_subject(
    context: &EffectRecognitionContext,
    sequence: &super::EffectSequenceNode,
) -> EffectRecognitionContext {
    let mut inherited = context.clone();
    let after = sequence.effects.last().map(|last| {
        super::permanent_subject::permanent_subject_after_effect(
            last,
            sequence.effects.len() - 1,
            context.permanent_subject_scope,
        )
    });
    let subject = reflexive_sacrificed_source(&sequence.effects).or_else(|| match after {
        Some(PermanentSubjectScope::Local(Some(
            reference @ (PermanentEffectReference::Source(_)
            | PermanentEffectReference::Attached(_)),
        ))) => Some(reference),
        _ => None,
    });
    if let Some(reference) = subject {
        inherited.permanent_subject_scope = PermanentSubjectScope::Local(Some(reference));
        inherited.permanent_subject_selector = None;
    } else if matches!(after, Some(PermanentSubjectScope::Local(Some(_))))
        || sequence
            .effects
            .last()
            .is_some_and(introduces_another_object)
    {
        // The producer's last action made another object the nearest
        // antecedent (`create an Equipment token named Axe ... When you do,
        // attach it to target creature you control`): that object is the
        // producer's resolution binding, which the reflexive ability does
        // not share (CR 603.12). `it` then names no object the reflexive
        // frame proves; it is never the enclosing source.
        inherited.permanent_subject_scope = PermanentSubjectScope::Local(None);
        inherited.permanent_subject_selector = None;
    }
    inherited
}

/// An action that creates, chooses or sacrifices an object other than the
/// ability's source (looking through an optional block): after it, the
/// nearest singular antecedent of `it` is that object, not the source.
fn introduces_another_object(effect: &super::LocalEffectNode) -> bool {
    use super::LocalEffectNode as Node;
    match effect {
        Node::CreateTokens(_)
        | Node::CreateNamedTokens(_)
        | Node::CreateExplicitTokens(_)
        | Node::Investigate(_)
        | Node::Amass(_)
        | Node::SelectedPermanents(_) => true,
        Node::Sacrifice(super::SacrificeEffectNode::Source(_)) => false,
        Node::Sacrifice(_) => true,
        Node::PlayerAction(action) => matches!(
            action.action,
            super::SingularPlayerAction::CreateTokens(_)
                | super::SingularPlayerAction::Sacrifice(_)
        ),
        Node::OptionalSequence(body) => body.effects.last().is_some_and(introduces_another_object),
        _ => false,
    }
}

/// An exile of an object other than the ability's source (a declared
/// target, a chosen or queried permanent, a card), looking through an
/// optional block: its lowering observes the exiled cards for a later card
/// pronoun of the same outcome.
fn exiles_another_object(effect: &super::LocalEffectNode) -> bool {
    match effect {
        super::LocalEffectNode::ZoneChange(zone_change) => {
            zone_change.action == super::ZoneChangeAction::Exile
        }
        super::LocalEffectNode::TargetCardZoneChange(zone_change) => {
            zone_change.action == super::CardZoneChangeAction::Exile
        }
        super::LocalEffectNode::SelectedPermanents(selected) => {
            selected.action == super::SelectedPermanentAction::Exile
        }
        super::LocalEffectNode::OptionalSequence(body) => {
            body.effects.last().is_some_and(exiles_another_object)
        }
        _ => false,
    }
}

/// The card selector of an ordinary card move of exactly one card onto the
/// battlefield (looking through an optional block), whose lowering always
/// binds the permanent it became; `None` for any other action, including
/// entries bound only when read in their own sequence (a library search, a
/// deployment, the source's own return).
fn always_bound_battlefield_entry(
    effect: &super::LocalEffectNode,
) -> Option<Option<TargetSelector>> {
    match effect {
        super::LocalEffectNode::CardAction(super::CardActionNode::Move { .. }) => {
            super::permanent_subject::moved_onto_battlefield_selector(effect)
        }
        super::LocalEffectNode::OptionalSequence(body) => {
            body.effects.last().and_then(always_bound_battlefield_entry)
        }
        _ => None,
    }
}

/// The card operand of the move a moved-onto-battlefield antecedent names,
/// looking through an optional block (`you may return it ...`).
fn moved_card_operand(effect: &super::LocalEffectNode) -> Option<&super::CardOperandNode> {
    match effect {
        super::LocalEffectNode::CardAction(super::CardActionNode::Move { cards, .. }) => {
            Some(cards)
        }
        super::LocalEffectNode::OptionalSequence(body) => {
            body.effects.last().and_then(moved_card_operand)
        }
        _ => None,
    }
}

/// The one declared party of a damage-prevention shield a later anaphor
/// names, with its party position (0: the protected recipient, 1: the
/// source whose damage is prevented, as `PreventDamageEffectNode::parties`
/// orders them): the protected target, else the targeted source when the
/// shield declares no protected target (`Prevent all damage target creature
/// would deal this turn. That creature ...`). The lowering binds exactly
/// this slot, so the parser and the lowering name the same declaration.
pub(in crate::oracle::canonical) fn prevention_declared_party_index(
    node: &super::PreventDamageEffectNode,
) -> Option<(usize, &super::TargetListNode)> {
    match (&node.recipient, &node.source) {
        (Some(super::DamagePartyNode::Targets(targets)), _) => Some((0, targets)),
        (_, Some(super::DamagePartyNode::Targets(targets))) if !node.recipient_also_source => {
            Some((1, targets))
        }
        _ => None,
    }
}

/// Publishes only the declared-target antecedent over `effects`, the
/// action being read included: a postposed condition (`Counter target spell
/// if its mana value is 2 or less`) reads the target its own action
/// declared, never that action's result (CR 601.2c, 608.2c).
pub(in crate::oracle::canonical) fn publish_installed_declared_target(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[super::LocalEffectNode],
) {
    let mut environment = installed_binding_environment(cursor);
    environment.declared_target = program_declared_target(effects);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// The latest exactly-one target slot whose selector does not guarantee a
/// battlefield permanent: the stack object of a counter or copy action, or
/// the recipient of damage or of a prevention shield written `any target`.
/// A later action that declares a target of its own is the nearer
/// declaration, so nothing earlier is published past it.
/// The recipient of the program's latest action when it dealt damage, as
/// a reference that declares nothing: one declared slot becomes the bound
/// target it is; a fixed or bound group is the same group. Several slots or
/// a variable slot have no single restatement.
fn restated_damage_recipient(
    effects: &[super::LocalEffectNode],
) -> Option<super::DamageRecipientNode> {
    let (effect_index, super::LocalEffectNode::DealDamage(damage)) =
        effects.iter().enumerate().last()?
    else {
        return None;
    };
    match &damage.recipient {
        super::DamageRecipientNode::Targets(targets) => match targets.slots.as_slice() {
            [slot] if slot.cardinality == super::TargetCardinality::EXACTLY_ONE => {
                // A targeted damage source occupies the action's first slot.
                (!matches!(damage.source, super::PermanentOperandNode::Targets(_))).then_some(
                    super::DamageRecipientNode::BoundObject(PermanentEffectReference::Target(
                        super::TargetBinding {
                            effect_index,
                            slot_index: 0,
                        },
                    )),
                )
            }
            _ => None,
        },
        super::DamageRecipientNode::All(groups)
            if groups
                .iter()
                .any(|group| matches!(group, super::DamageRecipientNode::Targets(_))) =>
        {
            None
        }
        recipient => Some(recipient.clone()),
    }
}

/// The exactly-one target slot of the program's latest damage action when
/// its selector may be a player (`BindingEnvironment::damaged_target`). A
/// latest damage action with any other recipient publishes nothing, so a
/// damaged-player condition never names an older action's target.
fn program_damaged_target(effects: &[super::LocalEffectNode]) -> Option<PlayerTargetAntecedent> {
    let (effect_index, damage) = effects
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, effect)| match effect {
            super::LocalEffectNode::DealDamage(damage) => Some((index, damage)),
            _ => None,
        })?;
    // A targeted damage source occupies the action's first slot.
    if matches!(damage.source, super::PermanentOperandNode::Targets(_)) {
        return None;
    }
    let super::DamageRecipientNode::Targets(targets) = &damage.recipient else {
        return None;
    };
    match targets.slots.as_slice() {
        [slot]
            if slot.cardinality == super::TargetCardinality::EXACTLY_ONE
                && (matches!(slot.selector, TargetSelector::Any)
                    || selector_admits_player(&slot.selector)) =>
        {
            Some(PlayerTargetAntecedent {
                binding: super::TargetBinding {
                    effect_index,
                    slot_index: 0,
                },
                selector: slot.selector.clone(),
            })
        }
        _ => None,
    }
}

fn program_declared_target(effects: &[super::LocalEffectNode]) -> Option<DeclaredTargetAntecedent> {
    for (effect_index, effect) in effects.iter().enumerate().rev() {
        let targets = match effect {
            super::LocalEffectNode::CounterSpell(node) if !node.event_spell => Some(&node.target),
            // A copy of an already bound spell declares nothing and leaves
            // that spell on the stack (CR 707.10): its declaration stays the
            // antecedent. A bound counter removes it and ends the search.
            super::LocalEffectNode::CopyStackObject(node)
                if !node.event_spell && node.bound.is_none() =>
            {
                Some(&node.target)
            }
            // A targeted damage source occupies the action's first slot.
            super::LocalEffectNode::DealDamage(node)
                if !matches!(node.source, super::PermanentOperandNode::Targets(_)) =>
            {
                match &node.recipient {
                    super::DamageRecipientNode::Targets(targets) => Some(targets),
                    _ => None,
                }
            }
            super::LocalEffectNode::PreventDamage(node) => match &node.recipient {
                Some(super::DamagePartyNode::Targets(targets)) => Some(targets),
                _ => None,
            },
            // `Choose any target.` / `Choose target spell.`: the slot the
            // instruction declared outside a permanent or player operand
            // (CR 115.1, 601.2c), named later by `that permanent or player`
            // or read by a condition.
            super::LocalEffectNode::Choose(node) => match &node.domain {
                super::ChoiceDomainNode::DeclaredTargets(targets) => Some(targets),
                _ => None,
            },
            // `You may choose new targets for target instant or sorcery
            // spell. Then copy that spell.` (CR 115.7, 608.2c): the spell
            // whose targets changed is still on the stack.
            super::LocalEffectNode::Retarget(node) => Some(&node.target),
            _ => None,
        };
        if let Some(targets) = targets {
            return match targets.slots.as_slice() {
                [slot]
                    if (slot.cardinality == super::TargetCardinality::EXACTLY_ONE
                        // `Choose up to one target creature spell. Its owner
                        // puts it ...`: the one slot, when it was filled; an
                        // unfilled one leaves the instruction without object.
                        || (matches!(effect, super::LocalEffectNode::Choose(_))
                            && slot.count.is_none()
                            && slot.cardinality.maximum == 1))
                        && !super::permanent_subject::selector_guarantees_permanent(
                            &slot.selector,
                        ) =>
                {
                    Some(DeclaredTargetAntecedent {
                        binding: super::TargetBinding {
                            effect_index,
                            slot_index: 0,
                        },
                        selector: slot.selector.clone(),
                    })
                }
                _ => None,
            };
        }
        if super::permanent_subject::target_slot_selector(effect, 0).is_some() {
            return None;
        }
    }
    None
}

/// Copies the action result the program parent published on the cursor
/// into an environment a context parent built (`for_permanent_context`),
/// so its references see the same antecedents as the program's. A singular
/// object a structural producer published for the clause being read (a
/// preposed condition's subject, a created trigger's event subject, a
/// performer's possessor) is that clause's nearest antecedent: it replaces
/// the context's, together with the frame the producer read it in.
pub(in crate::oracle::canonical) fn inherit_installed_action_result(
    environment: &mut BindingEnvironment,
    cursor: &OracleTokenCursor<'_>,
) {
    let installed = installed_binding_environment(cursor);
    if environment.result_object.is_none() {
        environment.result_object = installed.result_object;
    }
    if environment.verbed_targets.is_empty() {
        environment.verbed_targets = installed.verbed_targets.clone();
    }
    // The program parent's lexical publications that no context field
    // carries: the permanent a closed conditional branch put onto the
    // battlefield and the zone the program just moved its source to.
    if environment.branch_moved_object.is_none() {
        environment.branch_moved_object = installed.branch_moved_object.clone();
    }
    if environment.source_relocation.is_none() {
        environment.source_relocation = installed.source_relocation;
    }
    // The spell a cast fact names answers only a bare pronoun; the context's
    // own object stays the antecedent of a nominal anaphor.
    if let Some(producer @ ObjectProducer::CastFactSpell(_)) = installed.object_producer {
        environment.object_producer = Some(producer);
        return;
    }
    if let Some(producer) = installed
        .object_producer
        .filter(|producer| *producer != ObjectProducer::CompetingConditionSubjects)
        && installed.object.is_some()
    {
        environment.frame = installed.frame;
        environment.object = installed.object;
        environment.local_object_scope = true;
        environment.object_producer = Some(producer);
    }
}

/// Publishes `object` as the antecedent `producer` gives the clause read
/// next on the cursor's installed environment. Every producer of this
/// module installs its antecedent through it.
fn publish_produced_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
    object: ObjectSubjectAntecedent,
    producer: ObjectProducer,
) {
    let mut environment = installed_binding_environment(cursor);
    environment.object = Some(object);
    environment.local_object_scope = true;
    environment.object_producer = Some(producer);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// The one object a preposed sentence condition is about, as the antecedent
/// of the clause it gates (`If this creature is a Spirit, it becomes ...`,
/// `If this spell was kicked, it deals 3 damage ...`, CR 608.2c): every atom
/// that names an object names the same singular permanent (the source, the
/// permanent it is attached to, or a declared permanent target), and a cast
/// fact or cast choice of the source spell names the source. An atom about a
/// player, the turn or the program's history names no object and does not
/// compete; two different objects, or none, publish nothing.
pub(in crate::oracle::canonical) fn preposed_condition_subject(
    condition: &super::ConditionNode,
) -> Option<PermanentEffectReference> {
    sole_condition_object(condition).filter(|object| {
        matches!(
            object,
            PermanentEffectReference::Source(_)
                | PermanentEffectReference::Attached(_)
                | PermanentEffectReference::Target(_)
        )
    })
}

/// Whether a preposed condition is about the permanent whose entry
/// triggered the ability (`If that enchantment is an Aura, ... it ...`):
/// it is then the nearest antecedent of the clause the condition gates,
/// before any object an earlier action of the program produced (CR 608.2c).
pub(in crate::oracle::canonical) fn condition_names_entering_permanent(
    condition: &super::ConditionNode,
) -> bool {
    sole_condition_object(condition)
        == Some(PermanentEffectReference::Observed(
            TypedObservedEventObject::EnteringPermanent,
        ))
}

/// The one permanent every object atom of `condition` names.
fn sole_condition_object(condition: &super::ConditionNode) -> Option<PermanentEffectReference> {
    fn subjects(
        condition: &super::ConditionNode,
        found: &mut Vec<Option<PermanentEffectReference>>,
    ) {
        match condition {
            super::BooleanConditionNode::Atom(atom) => found.push(atom_subject(atom)),
            super::BooleanConditionNode::Not(inner) => subjects(inner, found),
            super::BooleanConditionNode::And(operands)
            | super::BooleanConditionNode::Or(operands) => {
                operands.iter().for_each(|operand| subjects(operand, found));
            }
        }
    }
    fn permanent(object: super::ConditionObjectReference) -> Option<PermanentEffectReference> {
        match object {
            super::ConditionObjectReference::Permanent(reference) => Some(reference),
            _ => None,
        }
    }
    fn atom_subject(atom: &super::ConditionAtom) -> Option<PermanentEffectReference> {
        match atom {
            super::ConditionAtom::ObjectSatisfies(node) => permanent(node.object),
            super::ConditionAtom::ObjectZone(node) => permanent(node.object),
            super::ConditionAtom::Compare(comparison) => compared_object(comparison),
            super::ConditionAtom::CastFact(super::CastFactNode {
                spell: super::CastSpellReference::Source(source),
                ..
            }) => Some(PermanentEffectReference::Source(*source)),
            // A choice the caster made for the ability's own source as it
            // was cast (`this spell was cast using teamwork`).
            super::ConditionAtom::CastChoice(_) => Some(PermanentEffectReference::Source(
                super::LocalObjectReference::SourceSelf,
            )),
            _ => None,
        }
    }
    let mut found = Vec::new();
    subjects(condition, &mut found);
    let mut named = found.into_iter().flatten();
    let first = named.next()?;
    named.all(|reference| reference == first).then_some(first)
}

/// Whether a preposed condition names its object only through cast facts or
/// cast choices of the source spell (`If this spell was kicked`).
fn preposed_condition_is_cast_fact(condition: &super::ConditionNode) -> bool {
    match condition {
        super::BooleanConditionNode::Atom(atom) => matches!(
            atom,
            super::ConditionAtom::CastFact(_) | super::ConditionAtom::CastChoice(_)
        ),
        super::BooleanConditionNode::Not(inner) => preposed_condition_is_cast_fact(inner),
        super::BooleanConditionNode::And(operands) | super::BooleanConditionNode::Or(operands) => {
            operands.iter().all(preposed_condition_is_cast_fact)
        }
    }
}

/// Whether the atoms of a preposed condition name two different objects
/// (`If this Equipment is a creature and equipped creature is a Warrior`):
/// a following pronoun has competing antecedents and names neither.
fn preposed_condition_names_several_objects(condition: &super::ConditionNode) -> bool {
    fn collect(condition: &super::ConditionNode, found: &mut Vec<PermanentEffectReference>) {
        match condition {
            super::BooleanConditionNode::Atom(_) => {
                if let Some(reference) = preposed_condition_subject(condition)
                    .filter(|reference| !found.contains(reference))
                {
                    found.push(reference);
                }
            }
            super::BooleanConditionNode::Not(inner) => collect(inner, found),
            super::BooleanConditionNode::And(operands)
            | super::BooleanConditionNode::Or(operands) => {
                operands.iter().for_each(|operand| collect(operand, found));
            }
        }
    }
    let mut found = Vec::new();
    collect(condition, &mut found);
    found.len() > 1
}

/// The diagnostic of a pronoun after a preposed condition about several
/// objects.
pub(in crate::oracle::canonical) const COMPETING_CONDITION_ANTECEDENTS: &str =
    "exactly one antecedent for the pronoun; the preceding condition names several objects";

/// Publishes the subject of a preposed sentence condition the program parent
/// just read (`preposed_condition_subject`) as the antecedent of the first
/// clause it gates. A declared target keeps the selector that declared it,
/// so a nominal anaphor still follows from it. A condition about no single
/// permanent publishes nothing and the clause keeps the program's
/// antecedents.
///
/// The program parent calls it once, right after the condition:
/// `super::publish_preposed_condition_antecedent(cursor, &condition);`
pub(in crate::oracle::canonical) fn publish_preposed_condition_antecedent(
    cursor: &mut OracleTokenCursor<'_>,
    condition: &super::ConditionNode,
) {
    // `If a player is dealt damage this way, they ...` (CR 608.2c): the
    // governed branch runs only when the damage action's one declared
    // target is a player, so `they` / `that player` names that target. A
    // damage action without such a slot publishes no player, and the
    // pronoun reader fails explicitly.
    // `If a permanent's ability is countered this way, activated abilities
    // of that permanent ...` (CR 113.7, 608.2c): the governed branch runs
    // only when the counter action recorded the ability's source, so `that
    // permanent` names that recorded battlefield permanent.
    if let Some(reader) = super::countered_permanent_ability_reader(condition) {
        publish_produced_antecedent(
            cursor,
            ObjectSubjectAntecedent {
                reference: PermanentEffectReference::ActionResult(super::ActionResultReference {
                    effect_index: reader,
                    permanent: true,
                }),
                selector: Some(TargetSelector::Object(ObjectPredicate::ObjectKind(
                    ObjectKind::Permanent,
                ))),
            },
            ObjectProducer::PreposedCondition,
        );
        return;
    }
    if super::is_damaged_player_condition(condition) {
        let mut environment = installed_binding_environment(cursor);
        if let Some(damaged) = environment.damaged_target.clone() {
            environment.player_target = Some(PlayerTargetAntecedent {
                binding: damaged.binding,
                selector: TargetSelector::Player(super::PlayerPredicate::Any),
            });
            cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
        }
        return;
    }
    // `create a token. If that enchantment is an Aura, attach it to the
    // token`: the condition restates the entering permanent after an action
    // made another object the nearest antecedent.
    if condition_names_entering_permanent(condition) {
        let installed = installed_binding_environment(cursor);
        if installed.local_object_scope {
            let selector = installed
                .frame
                .event_object
                .as_ref()
                .map(|slot| TargetSelector::Object(slot.predicate.clone()));
            publish_produced_antecedent(
                cursor,
                ObjectSubjectAntecedent {
                    reference: PermanentEffectReference::Observed(
                        TypedObservedEventObject::EnteringPermanent,
                    ),
                    selector,
                },
                ObjectProducer::PreposedCondition,
            );
        }
        return;
    }
    let Some(reference) = preposed_condition_subject(condition) else {
        // Two objects compete: the pronoun names neither, and a reader
        // that finds no other antecedent reports the competition.
        if preposed_condition_names_several_objects(condition) {
            let mut environment = installed_binding_environment(cursor);
            environment.object_producer = Some(ObjectProducer::CompetingConditionSubjects);
            cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
        }
        return;
    };
    let installed = installed_binding_environment(cursor);
    // A cast fact or cast choice is about the resolving spell: a bare
    // pronoun of the gated clause names it (`If this spell was kicked, it
    // deals 2 damage ...`, CR 120.3, 608.2c), while a nominal anaphor (`If
    // this spell was kicked, that creature gets -2/-0 instead`, `instead
    // put that card onto the battlefield`) keeps the program's own earlier
    // object or card antecedent, which the spell is not. The singular
    // object antecedent is therefore left as it is.
    if preposed_condition_is_cast_fact(condition) {
        let PermanentEffectReference::Source(source) = reference else {
            return;
        };
        let mut environment = installed;
        environment.object_producer = Some(ObjectProducer::CastFactSpell(source));
        cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
        return;
    }
    let selector = match reference {
        PermanentEffectReference::Target(binding) => {
            let declared = installed
                .declared_objects
                .iter()
                .find(|declared| declared.binding == binding)
                .map(|declared| declared.selector.clone())
                .or_else(|| narrowed_declared_target(&installed, binding, condition));
            // Only a declared battlefield permanent is a clause subject.
            let Some(selector) = declared else {
                return;
            };
            Some(selector)
        }
        _ => None,
    };
    publish_produced_antecedent(
        cursor,
        ObjectSubjectAntecedent {
            reference,
            selector,
        },
        ObjectProducer::PreposedCondition,
    );
}

/// A declared target that need not be a permanent (`any target`, CR 115.4)
/// which a preposed condition proves to be one (`deals 2 damage to any
/// target. If it's a creature, it can't block this turn`): every atom of
/// the condition is a positive test of that target, and one of them tests
/// a predicate only a battlefield permanent satisfies (a player satisfies
/// no object predicate). The gated clause reads it as that permanent,
/// with the tested predicate as its selector; a negated or disjunctive
/// condition proves nothing and publishes nothing.
fn narrowed_declared_target(
    installed: &BindingEnvironment,
    binding: super::TargetBinding,
    condition: &super::ConditionNode,
) -> Option<TargetSelector> {
    fn positive_tests(
        condition: &super::ConditionNode,
        binding: super::TargetBinding,
        found: &mut Vec<ObjectPredicate>,
    ) -> bool {
        match condition {
            super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node)) => {
                if node.object
                    != super::ConditionObjectReference::Permanent(PermanentEffectReference::Target(
                        binding,
                    ))
                {
                    return false;
                }
                // `If it isn't a creature` / `if it's a creature or a
                // planeswalker` proves no single permanent predicate.
                if matches!(
                    node.predicate,
                    ObjectPredicate::Not(_) | ObjectPredicate::Union(_)
                ) {
                    return false;
                }
                found.push(node.predicate.clone());
                true
            }
            super::BooleanConditionNode::And(operands) => operands
                .iter()
                .all(|operand| positive_tests(operand, binding, found)),
            _ => false,
        }
    }
    installed
        .declared_target
        .as_ref()
        .filter(|target| target.binding == binding)?;
    let mut tested = Vec::new();
    if !positive_tests(condition, binding, &mut tested) {
        return None;
    }
    let predicate = match tested.len() {
        0 => return None,
        1 => tested.pop()?,
        _ => ObjectPredicate::Intersection(tested),
    };
    let selector = TargetSelector::Object(predicate);
    super::permanent_subject::selector_guarantees_permanent(&selector).then_some(selector)
}

/// The antecedent of the actions a trigger created by an effect governs
/// (CR 603.7c-e): the subject of its own event while it is still a
/// permanent (`Whenever a creature attacks this turn, it gains lifelink`),
/// with the predicate the event wrote for it. A created trigger is a new
/// frame: the creating program's lexical antecedents are not its own. An
/// event whose subject is no permanent (a player, a departed object, a
/// spell) publishes no object.
///
/// The created-rule parent calls it while it installs the rule's frame:
/// `super::bind_created_rule_subject(&mut environment, &frame);`
pub(in crate::oracle::canonical) fn bind_created_rule_subject(
    environment: &mut BindingEnvironment,
    frame: &FrameBindings,
) {
    let Some(slot) = frame
        .event_object
        .as_ref()
        .filter(|slot| slot.subject && !slot.departed)
    else {
        return;
    };
    environment.object = Some(ObjectSubjectAntecedent {
        reference: slot.reference,
        selector: Some(TargetSelector::Object(slot.predicate.clone())),
    });
    environment.local_object_scope = true;
    environment.object_producer = Some(ObjectProducer::CreatedTriggerEvent);
}

/// The possessor of a performer subject (`its owner`, `this creature's
/// owner`, `enchanted creature's controller`) as the antecedent of the
/// performer's predicate (`... shuffles it into their library`, CR 108.3,
/// 109.4): the source or the permanent it is attached to, which a pronoun of
/// the predicate names, or the permanent linked to the source (`that
/// creature's controller sacrifices it`, CR 607.2a). A declared target
/// already is the program's own antecedent, and any other object publishes
/// nothing.
pub(in crate::oracle::canonical) fn publish_performer_possessor(
    cursor: &mut OracleTokenCursor<'_>,
    performer: &PlayerEffectSubject,
) {
    let PlayerEffectSubject::ObjectRelation { object, .. } = performer else {
        return;
    };
    if !matches!(
        object,
        PermanentEffectReference::Source(_)
            | PermanentEffectReference::Attached(_)
            | PermanentEffectReference::Observed(TypedObservedEventObject::SourceLinkedPermanent)
    ) {
        return;
    }
    publish_produced_antecedent(
        cursor,
        ObjectSubjectAntecedent {
            reference: *object,
            selector: None,
        },
        ObjectProducer::PerformerPossessor,
    );
}

/// Whether a trigger event names the ability's own card or permanent as the
/// object of a player's action, wherever that action put it: `When you
/// cycle this card` (CR 702.29), `When you discard this card` (CR 701.9),
/// `When you sacrifice this Aura` (CR 701.21), `Whenever one or more +1/+1
/// counters are put on this creature` (CR 122.6). A trigger condition list
/// names it when every member names the source as its object or subject
/// (`When you cycle this card and when this creature dies`).
///
/// A cast whose every target alternative is the source (`Whenever you cast a
/// spell that targets this creature`, CR 115.1) records two objects of
/// different kinds: the spell (`that spell`) and the targeted source. A
/// permanent operand's `it` takes the one kind-compatible antecedent, the
/// source; spell readers keep the cast record (`event_spell`).
pub(in crate::oracle::canonical) fn event_names_source_object(
    event: &super::GenericTriggerEventNode,
) -> bool {
    use super::{GenericTriggerEventNode as Event, LocalTriggerEventNode as Local};
    fn source_subject(event: &Event) -> bool {
        matches!(
            event,
            Event::SourceTransition(_)
                | Event::SourceEvent(_)
                | Event::SourceCounterState(_)
                | Event::Local(
                    Local::SourceEntered { .. }
                        | Local::SourceAttacked { .. }
                        | Local::SourceDealtDamage { .. }
                        | Local::CombatDamageToPlayer { .. }
                )
        )
    }
    match event {
        Event::Local(Local::SourceCycled { .. }) => true,
        // `Whenever a +1/+1 counter is removed from this creature, put two
        // +1/+1 counters on it` (CR 122.1): the object that lost the counter
        // is the source.
        Event::Local(Local::LastCounterRemoved { .. } | Local::CounterRemoved { .. }) => true,
        Event::Local(Local::PlayerEvent {
            card: Some(card),
            one_or_more: false,
            ..
        }) => card.is_source_card(),
        // `Whenever you tap this creature for mana, it deals 1 damage to
        // you` (CR 106.12) or `whenever you crank this Contraption`
        // (`contraption.rs`): the tapped or cranked permanent of the
        // occurrence is the source itself.
        Event::Local(Local::PlayerEvent {
            card: None,
            permanent: Some(permanent),
            one_or_more: false,
            ..
        }) => permanent.is_source_card(),
        // `When you set this scheme in motion, it deals ...` (CR 701.32,
        // 904.9): the scheme set in motion is the source itself.
        Event::Local(Local::CommandZone(super::CommandZoneEventNode::SourceSchemeSetInMotion)) => {
            true
        }
        Event::Sacrificed(node) => node.source && node.object.is_none() && !node.one_or_more,
        Event::SpellCast(node) => node.targets.as_ref().is_some_and(|targets| {
            !targets.alternatives.is_empty()
                && targets
                    .alternatives
                    .iter()
                    .all(|target| matches!(target, super::SpellTargetNode::Source))
        }),
        Event::CounterPlacement(node) => {
            matches!(node.recipient, super::CounterRecipient::Source(_))
        }
        Event::Conditioned { event, .. } => event_names_source_object(event),
        Event::Compound(members) => {
            members.iter().any(event_names_source_object)
                && members
                    .iter()
                    .all(|member| event_names_source_object(member) || source_subject(member))
        }
        _ => false,
    }
}

/// The source as the object of its trigger's event (`event_names_source_object`)
/// is the antecedent of the body's pronoun, read by its last known
/// information once the action moved it (CR 113.7a, 608.2h): `When you
/// cycle this card, it deals 6 damage to any target`.
///
/// The trigger parent calls it while it builds the guard and body context:
/// `super::bind_source_event_object(&mut context, event);`
pub(in crate::oracle::canonical) fn bind_source_event_object(
    context: &mut EffectRecognitionContext,
    event: &super::GenericTriggerEventNode,
) {
    if event_names_source_object(event) {
        context.source_anaphor_binding =
            super::SourceAnaphorBinding::EventSubject(super::LocalObjectReference::SourceSelf);
    }
}

/// The singular permanent targets an enclosing sequence declared, published
/// for a `you may` body that declares none of its own (`Return target
/// creature to its owner's hand. If you win, you may put that creature on
/// top of its owner's library instead.`, CR 601.2c, 608.2c). The body's
/// lowering inherits the enclosing target bindings only then, so a body
/// with its own target keeps its own declarations alone.
pub(in crate::oracle::canonical) fn publish_installed_inherited_declared_objects(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[super::LocalEffectNode],
    inherited: &[DeclaredTargetAntecedent],
) {
    if inherited.is_empty()
        || effects
            .iter()
            .any(|effect| super::permanent_subject::declared_target_list(effect).is_some())
    {
        return;
    }
    let mut environment = installed_binding_environment(cursor);
    environment.declared_objects = inherited.to_vec();
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// The singular permanent targets `effects` declared, with the enclosing
/// scope's inherited ones first (`EffectRecognitionContext::
/// inherited_declared_objects`), for the `you may` sentence read next.
pub(in crate::oracle::canonical) fn enclosing_declared_objects(
    effects: &[super::LocalEffectNode],
    inherited: &[DeclaredTargetAntecedent],
) -> Vec<DeclaredTargetAntecedent> {
    let own = program_declared_objects(effects);
    if own.is_empty() {
        return inherited.to_vec();
    }
    own
}

/// The same producer contract over the environment the program parent just
/// installed on the cursor for the action it reads next.
pub(in crate::oracle::canonical) fn publish_installed_program_antecedents(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[super::LocalEffectNode],
) {
    let environment = publish_program_antecedents(installed_binding_environment(cursor), effects);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// Publishes, on the installed environment, the latest player target the
/// program's actions declared (`program_player_target`), for a reader that
/// follows every action of its sentence (`where X is the number of cards in
/// that player's hand`, CR 107.3, 608.2c). The environment installed before
/// the sentence's last action predates that declaration. Without such a
/// declaration the environment is left unchanged.
pub(in crate::oracle::canonical) fn publish_installed_player_target(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[super::LocalEffectNode],
) {
    let Some(declared) = program_player_target(effects) else {
        return;
    };
    let mut environment = installed_binding_environment(cursor);
    environment.player_target = Some(declared);
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// True when a target selector admits a player as one of its alternatives.
fn selector_admits_player(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Player(_) => true,
        TargetSelector::Union(branches) => branches.iter().any(selector_admits_player),
        TargetSelector::Any
        | TargetSelector::Object(_)
        | TargetSelector::ControlledObject { .. }
        | TargetSelector::StackItem(_) => false,
    }
}

/// The latest exactly-one target slot of a damage recipient whose selector
/// admits a player (`deals 3 damage to target player or planeswalker`).
/// `any target` is not published: it may be a creature, so `that player`
/// does not name it.
fn program_player_target(effects: &[super::LocalEffectNode]) -> Option<PlayerTargetAntecedent> {
    effects
        .iter()
        .enumerate()
        .rev()
        .find_map(|(effect_index, effect)| match effect {
            super::LocalEffectNode::DealDamage(damage) => match &damage.recipient {
                super::DamageRecipientNode::Targets(targets) => match targets.slots.as_slice() {
                    [slot]
                        if slot.cardinality == super::TargetCardinality::EXACTLY_ONE
                            && selector_admits_player(&slot.selector) =>
                    {
                        Some(PlayerTargetAntecedent {
                            binding: super::TargetBinding {
                                effect_index,
                                slot_index: 0,
                            },
                            selector: slot.selector.clone(),
                        })
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
}

/// An object set an earlier action of the same program declared or produced
/// (CR 608.2c): every object of one plural target slot, or the tokens one
/// creation action created. Its number is the one the producer stated, so a
/// singular anaphor never names several objects and a plural one never
/// names a single declared object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectSetAntecedent {
    /// What the set denotes when a later reference names it.
    pub denotes: ObjectSetDenotation,
    /// The declared selector, or the card types the created tokens have, a
    /// nominal anaphor must follow from. `None` when the producer states no
    /// type (a token copy of an object).
    pub selector: Option<TargetSelector>,
    /// `Singular` only when the producer stated exactly one object (`create a
    /// token`); a declared slot of several targets is `Plural`.
    pub number: GrammaticalNumber,
    /// The set is created tokens, so `token`/`tokens` names it.
    pub tokens: bool,
}

/// A plural player set an earlier action of the same program declared or
/// named (CR 115.1, 608.2c): the players one target declaration of several
/// players declared (`Choose two target players.`), a population an action
/// was performed by or dealt damage to (`each opponent ...`), or the
/// declared players of a distributive performer (`two target players each
/// ...`). It is the player counterpart of [`ObjectSetAntecedent`] in the one
/// antecedent registry: `members` is the distributive performer every member
/// of the set is, so a later `each of them`, `they each` or `those players`
/// performs its clause once per member, in turn order (CR 101.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerSetAntecedent {
    pub members: super::PerformerNode,
}

/// The plural antecedent of the registry a plural pronoun names: the object
/// set the preceding action declared or produced, or else the player set it
/// declared or named. A pronoun (`each of them`, `they`, `them`) states no
/// noun, so the kind of the producer's set types the anaphor; the two never
/// compete because one action produces at most one plural set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PluralAntecedent<'a> {
    Objects(&'a ObjectSetAntecedent),
    Players(&'a PlayerSetAntecedent),
}

impl BindingEnvironment {
    /// The plural antecedent a pronoun without a noun names: the program's
    /// object set, the batch event's recorded objects, else the program's
    /// player set (`PluralAntecedent`). `None` when no producer published one.
    pub(in crate::oracle::canonical) fn plural_antecedent(&self) -> Option<PluralAntecedent<'_>> {
        self.objects
            .as_ref()
            .or(self.frame.event_objects.as_ref())
            .map(PluralAntecedent::Objects)
            .or_else(|| self.players.as_ref().map(PluralAntecedent::Players))
    }
}

/// The player set the immediately preceding action declared or named, as
/// the registry's plural player antecedent (`player_antecedent.rs` owns the
/// producers; this only registers them).
fn program_player_set(effects: &[super::LocalEffectNode]) -> Option<PlayerSetAntecedent> {
    super::prior_player_set_performer(effects).map(|members| PlayerSetAntecedent { members })
}

/// The diagnostic of a plural pronoun read as an object subject when the
/// preceding action declared or named a set of players: the pronoun is the
/// player set's distributive performer, which the clause's performer reader
/// owns (`performer.rs`).
pub(in crate::oracle::canonical) const PLAYER_SET_FOR_OBJECT_SET: &str = "an object set for the pronoun; the preceding action declared or named a set of players, whose members perform the clause";

/// What an object set denotes when a later reference names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ObjectSetDenotation {
    /// A declared target set (`TargetSet(slot)`) or the created tokens
    /// (`Observed(CreatedTokens)`), recorded by the runtime.
    Bound(PermanentEffectReference),
    /// The members of a battlefield collection an action just affected,
    /// read again by the same query: the preceding action changes none of
    /// the characteristics the query tests (`prior_object_set` proves it),
    /// so no object joins or leaves the set between the two actions
    /// (CR 608.2c; nothing else happens during the resolution).
    Collection {
        query: super::ObjectQueryNode,
        exclude_source: bool,
    },
}

impl ObjectSetDenotation {
    fn bound(&self) -> Option<PermanentEffectReference> {
        match self {
            Self::Bound(reference) => Some(*reference),
            Self::Collection { .. } => None,
        }
    }

    /// The permanent operand a reference to the set reads.
    fn operand(&self) -> super::PermanentOperandNode {
        match self {
            Self::Bound(reference) => super::PermanentOperandNode::BoundReference(*reference),
            Self::Collection {
                query,
                exclude_source,
            } => super::PermanentOperandNode::Collection {
                objects: query.clone(),
                exclude_source: *exclude_source,
            },
        }
    }
}

/// The index space of the objects a batch event recorded (`Whenever one or
/// more creatures attack, ... those creatures`, CR 603.2c): one reserved
/// action-result key, disjoint from every action index, from the outcome
/// producer space (`PRIOR_STEP_RESULT_OFFSET`), from the moved-onto-
/// battlefield set (`MOVED_ONTO_BATTLEFIELD_SET`) and from loop variables
/// (`ITERATION_MEMBER_OFFSET`). It is lowered directly to the trigger's
/// recorded objects (`EVENT_OBJECT_SET_DECISION`), never to an action's
/// result binding.
pub(in crate::oracle::canonical) const EVENT_OBJECT_SET: usize = (1 << 21) + 1;

/// The trigger decision under which the runtime records every object a
/// batch event matched, in event order (`triggeringPermanentIds`). The
/// attack batches and the tapped-permanent batch write it.
pub(in crate::oracle::canonical) const EVENT_OBJECT_SET_DECISION: &str = "triggeringPermanentIds";

/// The plural reference to every object the triggering batch event matched.
pub(in crate::oracle::canonical) fn event_object_set_reference() -> PermanentEffectReference {
    PermanentEffectReference::ActionResult(super::ActionResultReference {
        effect_index: EVENT_OBJECT_SET,
        permanent: true,
    })
}

/// The object set a batch event records, as the frame's plural antecedent
/// (`FrameBindings::event_objects`, CR 603.2c): every object a `one or
/// more` / `N or more` subject matched in one simultaneous event, published
/// from the start of the effect program. The set is the event's own
/// predicate, so `those creatures` must follow from it. The event families
/// whose runtime matcher records its members:
///
/// - the attackers of one attack declaration (`Whenever one or more
///   creatures you control attack`, `Whenever you attack with one or more
///   other creatures`, CR 508.1); the runtime never counts the observing
///   source among `other` attackers;
/// - the permanents that died together (`Whenever one or more nontoken
///   creatures you control die`, CR 700.4), read with their last known
///   information once they left the battlefield (CR 603.10a, 608.2h);
/// - the sources of one combat damage step to a player (`Whenever one or
///   more creatures you control deal combat damage to a player`, `... deal
///   combat damage to you`, CR 510.2);
/// - the permanents tapped together (`become tapped`, CR 701.26a);
/// - the cards that left the controller's graveyard together, and the
///   cards put into a graveyard together (CR 400.7: each is read where it
///   now is).
///
/// A per-object event (`Whenever a creature dies`) records one object, the
/// singular event object, and publishes no set. The source coordinated into
/// the attackers, `alone`, an attacked recipient other than one player
/// relation, a source exclusion the matcher does not apply, and any other
/// event publish nothing.
pub(in crate::oracle::canonical) fn event_object_set(
    event: &super::GenericTriggerEventNode,
) -> Option<ObjectSetAntecedent> {
    let set = |predicate: &ObjectPredicate| ObjectSetAntecedent {
        denotes: ObjectSetDenotation::Bound(event_object_set_reference()),
        selector: Some(TargetSelector::Object(predicate.clone())),
        number: GrammaticalNumber::Plural,
        tokens: false,
    };
    match event {
        super::GenericTriggerEventNode::Conditioned { event, .. } => event_object_set(event),
        super::GenericTriggerEventNode::Object(node)
            if matches!(
                node.subject.multiplicity,
                super::EventMultiplicity::PerEvent { .. }
            ) && object_event_records_member_set(node) =>
        {
            Some(set(&node.subject.query.predicate))
        }
        super::GenericTriggerEventNode::Local(super::LocalTriggerEventNode::AttackDeclaration(
            node,
        )) if node.source.is_none()
            && node.attacker == super::EventActorScope::Controller
            && matches!(
                node.attackers.multiplicity,
                super::EventMultiplicity::PerEvent { .. }
            )
            // `attack with one or more other creatures`: the matcher keeps
            // the observing source out of the recorded attackers.
            && !node.attackers.query.exclude_source =>
        {
            Some(set(&node.attackers.query.predicate))
        }
        _ => None,
    }
}

/// Whether the runtime matcher of one `one or more` object event records
/// the members it matched (`event_object_set`). The verb, not the subject
/// noun, decides; a source exclusion is refused by every batch matcher
/// below, so it never publishes a set either.
fn object_event_records_member_set(node: &super::ObjectEventNode) -> bool {
    if node.subject.exclude_source || node.subject.query.exclude_source {
        return false;
    }
    match node.verb {
        super::ObjectEventVerb::Attack => {
            !node.alone
                && matches!(
                    node.attacked.as_slice(),
                    [] | [super::AttackedRecipientNode::Player(_)]
                )
        }
        // The combat-damage batch to a player (CR 510.2): one trigger per
        // damaged player and step, its sources gathered.
        super::ObjectEventVerb::DealCombatDamageToPlayer => node.attacked.is_empty(),
        // `deal combat damage to you`: the received-combat observer.
        super::ObjectEventVerb::DealDamage => node.damage.as_ref().is_some_and(|damage| {
            damage.kind == super::DamageKind::Combat
                && damage.recipient
                    == Some(super::DamageRecipient::Player(
                        super::EventActorScope::Controller,
                    ))
                && damage.alternatives.is_empty()
                && damage.amount.is_none()
                && node.subject.query.controller.is_none()
        }),
        super::ObjectEventVerb::Die
        | super::ObjectEventVerb::BecomeTapped
        | super::ObjectEventVerb::LeaveControllerGraveyard => true,
        // A card arriving in a graveyard, not a permanent's departure.
        super::ObjectEventVerb::PutIntoGraveyard(..) => !node.arrival_departs_battlefield(),
        _ => false,
    }
}

/// The token width of the target union anaphor after `that`: three words,
/// `NOUN or player` / `player or NOUN`.
const TARGET_UNION_WIDTH: usize = 3;

/// Lexical lookahead for the target union anaphor `that NOUN or player` /
/// `that player or NOUN` (`that permanent or player`, `that player or
/// planeswalker`, `that creature or player`, CR 115.4, 608.2c), `offset`
/// tokens after the cursor: the registered nominal of its permanent
/// alternative. It proves no binding.
fn target_union_nominal(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<TargetNominal> {
    let is = |index: usize, expected: &str| {
        cursor
            .peek_ahead(offset + index)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let plain_nominal = |index: usize| {
        let at = cursor.position() + offset + index;
        cursor
            .token_slice(at, at + 1)
            .first()
            .filter(|token| token.token_type != "possessiveTypeWord")
            .and_then(|token| registered_nominal(&token.raw))
    };
    if !is(1, "or") {
        return None;
    }
    if is(2, "player") {
        plain_nominal(0)
    } else if is(0, "player") {
        plain_nominal(2)
    } else {
        None
    }
}

/// Lexical lookahead for `that NOUN or player` at the cursor.
pub(in crate::oracle::canonical) fn any_target_union_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && target_union_nominal(cursor, 1).is_some()
}

/// True when `selector` admits both a player and a battlefield permanent:
/// `any target`, or a union with a player branch and an object branch
/// (`target creature or player`, CR 115.4).
fn selector_admits_permanent_and_player(selector: &TargetSelector) -> bool {
    fn admits_object(selector: &TargetSelector) -> bool {
        match selector {
            TargetSelector::Any
            | TargetSelector::Object(_)
            | TargetSelector::ControlledObject { .. } => true,
            TargetSelector::Union(branches) => branches.iter().any(admits_object),
            TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
        }
    }
    *selector == TargetSelector::Any
        || (selector_admits_player(selector) && admits_object(selector))
}

/// The diagnostic of an any-target union anaphor without its declaration.
pub(in crate::oracle::canonical) const ANY_TARGET_UNION_MISSING: &str = "a singular target this program declared that may be a permanent or a player (`any target`, `target creature or player`) for `that permanent or player`";

/// True when the union anaphor `that NOUN or player` names `selector`: it
/// admits a player and a permanent, and `NOUN` names every permanent
/// alternative (CR 115.4). `permanent` names any such selector, `any target`
/// included; another nominal names only a union whose object branches it
/// names (`that player or planeswalker` after `target player or
/// planeswalker`), never `any target`, which may be a creature or a
/// planeswalker.
fn target_union_names_selector(selector: &TargetSelector, nominal: TargetNominal) -> bool {
    if nominal == TargetNominal::Domain(ObjectKind::Permanent) {
        return selector_admits_permanent_and_player(selector);
    }
    match selector {
        TargetSelector::Union(branches) => {
            selector_admits_permanent_and_player(selector)
                && branches.iter().all(|branch| {
                    matches!(branch, TargetSelector::Player(_))
                        || selector_names_nominals(branch, &[nominal])
                })
        }
        _ => false,
    }
}

/// The one singular target the program declared that the union anaphor
/// `that NOUN or player` names (`target_union_names_selector`; `Choose any
/// target. ... deals damage to that permanent or player`, `deals 2 damage to
/// any target. ... that permanent or player`, CR 115.4, 608.2c): the latest
/// declaration that does not guarantee a permanent, else the latest player
/// target. It is the declared slot itself: the runtime reads the declared
/// object or player, whichever it is. A target declared only among
/// permanents or only among players is not named by the union and keeps
/// the diagnostic.
fn resolve_target_union_antecedent(
    environment: &BindingEnvironment,
    nominal: TargetNominal,
) -> Result<PermanentEffectReference, &'static str> {
    if let Some(target) = environment
        .declared_target
        .as_ref()
        .filter(|target| target_union_names_selector(&target.selector, nominal))
    {
        return Ok(PermanentEffectReference::Target(target.binding));
    }
    if let Some(target) = environment
        .player_target
        .as_ref()
        .filter(|target| target_union_names_selector(&target.selector, nominal))
    {
        return Ok(PermanentEffectReference::Target(target.binding));
    }
    Err(ANY_TARGET_UNION_MISSING)
}

/// `that NOUN or player` as an operand that may be a player: the declared
/// target slot it names (`resolve_target_union_antecedent`). Only a
/// consumer that accepts a player as well as a permanent (a damage
/// recipient, CR 120.1) calls it; a permanent operand never does.
pub(in crate::oracle::canonical) fn recognize_any_target_union_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    cursor.enter("reference.any-target-anaphor");
    cursor.consume("that")?;
    let nominal = target_union_nominal(cursor, 0)
        .ok_or_else(|| cursor.fail("`NOUN or player` after `that`"))?;
    cursor.enter("reference.any-target-anaphor.antecedent");
    let reference = resolve_target_union_antecedent(environment, nominal)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.advance_to(cursor.position() + TARGET_UNION_WIDTH)?;
    Ok(reference)
}

impl BindingEnvironment {
    /// The environment of a reference read directly by a context parent: its
    /// frame bindings and its proven permanent antecedent.
    pub(in crate::oracle::canonical) fn for_permanent_context(
        context: &EffectRecognitionContext,
    ) -> Self {
        Self {
            frame: FrameBindings::from_context(context),
            local_object_scope: matches!(
                context.permanent_subject_scope,
                PermanentSubjectScope::Local(_)
            ),
            object: super::permanent_subject::proven_read_antecedent(context).map(|reference| {
                ObjectSubjectAntecedent {
                    reference,
                    selector: match reference {
                        PermanentEffectReference::Target(_)
                        | PermanentEffectReference::Observed(
                            TypedObservedEventObject::MovedOntoBattlefield,
                        ) => context.permanent_subject_selector.clone(),
                        _ => None,
                    },
                }
            }),
            player: None,
            subject: None,
            distributive_subject: false,
            subject_declaration: None,
            effect_index: context.current_effect_index,
            action_result: None,
            performance_producer: None,
            sentence_player: None,
            number: None,
            objects: None,
            players: None,
            player_target: None,
            result_object: None,
            declared_target: None,
            restated_damage_recipient: None,
            damaged_target: None,
            restated_damage_amount: None,
            costed_spell: false,
            card_target: None,
            verbed_targets: Vec::new(),
            unless_payer: None,
            declared_objects: Vec::new(),
            chosen_objects: Vec::new(),
            acting_player: false,
            object_producer: None,
            damage_source: None,
            declared_damage_source: None,
            sibling_target_slot: false,
            source_relocation: None,
            branch_moved_object: None,
            source_attachment: context.source_attachment,
        }
    }
}

/// Reads with `environment` installed on the cursor, then restores the
/// enclosing environment. Every slot installer of this module uses it.
fn with_installed_environment<T>(
    cursor: &mut OracleTokenCursor<'_>,
    environment: BindingEnvironment,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let enclosing = cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
    let result = read(cursor);
    cursor.replace_binding_environment(enclosing);
    result
}

/// What an outcome connector observes about its producer (CR 608.2c,
/// 603.12): whether the preceding instruction or cost was actually
/// performed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PerformanceOutcome {
    /// `If you do, …`: the body resolves only if the producer was performed.
    Performed,
    /// `If you don't, …`: the body resolves only if it was not performed.
    Declined,
    /// `When you do, …`: performing it creates a reflexive triggered ability
    /// that chooses its own targets (CR 603.12).
    Reflexive,
}

/// Who performs the producer an outcome connector names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum OutcomePerformer {
    /// `you may …`: the ability controller (`If you do`).
    Controller,
    /// `that player may …`: another player the environment names (`If they
    /// do`, `If that player does`, `If the player does`).
    OtherPlayer,
    /// A mandatory instruction: its performer is the instruction's own
    /// subject, which the connector's subject does not restate.
    Instruction,
}

/// The ActionResult antecedent of an outcome connector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActionResultSlot {
    pub performer: OutcomePerformer,
}

/// The grammatical subject of an outcome connector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectorSubject {
    You,
    OtherPlayer,
}

impl ActionResultSlot {
    fn admits(self, subject: ConnectorSubject) -> bool {
        match self.performer {
            OutcomePerformer::Controller => subject == ConnectorSubject::You,
            OutcomePerformer::OtherPlayer => subject == ConnectorSubject::OtherPlayer,
            OutcomePerformer::Instruction => true,
        }
    }
}

/// Lexical reading of `if|when SUBJECT do(es)|don't|doesn't ,` at `offset`:
/// the outcome, its subject and the connector's token width. It proves no
/// binding; `recognize_outcome_connector` resolves the subject.
fn outcome_connector_parts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(PerformanceOutcome, ConnectorSubject, usize)> {
    let word = |index: usize| {
        cursor
            .peek_ahead(offset + index)
            .map(str::to_ascii_lowercase)
    };
    // The connector's subject is the producer's performer: `you`, or another
    // player named by `they` / `that player` / `the player` (CR 608.2c).
    let (subject, subject_width, singular) = match (word(1)?.as_str(), word(2).as_deref()) {
        ("you", _) => (ConnectorSubject::You, 1, false),
        ("they", _) => (ConnectorSubject::OtherPlayer, 1, false),
        ("that" | "the", Some("player")) => (ConnectorSubject::OtherPlayer, 2, true),
        _ => return None,
    };
    let verb = word(1 + subject_width)?;
    // `If you pay,` / `If they don't pay,` restate an optional payment the
    // way `If you do,` restates any optional action (CR 608.2c, 118.12): the
    // payment verb names the same outcome as the pro-verb.
    let restated_payment = word(2 + subject_width).as_deref() == Some("pay");
    let outcome = match (word(0)?.as_str(), verb.as_str(), singular) {
        ("if", "do" | "pay", false) | ("if", "does" | "pays", true) => {
            PerformanceOutcome::Performed
        }
        ("if", "don't" | "don’t", false) | ("if", "doesn't" | "doesn’t", true) => {
            PerformanceOutcome::Declined
        }
        ("when", "do", false) | ("when", "does", true) => PerformanceOutcome::Reflexive,
        _ => return None,
    };
    let negated_payment = restated_payment && outcome == PerformanceOutcome::Declined;
    let width = 2 + subject_width + usize::from(negated_payment);
    (word(width)?.as_str() == ",").then_some((outcome, subject, width + 1))
}

/// Lexical lookahead: the outcome and token width of a connector at
/// `offset`. It commits nothing.
pub(in crate::oracle::canonical) fn outcome_connector_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(PerformanceOutcome, usize)> {
    outcome_connector_parts(cursor, offset).map(|(outcome, _, width)| (outcome, width))
}

/// True when the first sentence after the cursor is followed by an outcome
/// connector. Lexical lookahead only; it commits nothing.
pub(in crate::oracle::canonical) fn outcome_connector_follows_first_sentence(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if raw == "." {
            return outcome_connector_at(cursor, offset + 1).is_some();
        }
        offset += 1;
    }
    false
}

/// Reads `If you do ,` / `If they don't ,` / `When that player does ,` at a
/// sentence start and resolves it against the environment's ActionResult
/// antecedent: the connector's subject must name the producer's performer.
pub(in crate::oracle::canonical) fn recognize_outcome_connector(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PerformanceOutcome> {
    cursor.enter("cost.outcome.connector");
    let (outcome, subject, width) = outcome_connector_parts(cursor, 0)
        .ok_or_else(|| cursor.fail("`If you do,`, `If you don't,` or `When you do,`"))?;
    cursor.enter("binding.action-result.performer");
    let slot = installed_binding_environment(cursor)
        .action_result
        .ok_or_else(|| cursor.fail("a preceding instruction or cost for the outcome connector"))?;
    cursor.require(
        slot.admits(subject),
        "an outcome connector whose subject names the performer of the preceding instruction",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    Ok(outcome)
}

/// Reads an outcome connector with `slot` as the ActionResult antecedent.
pub(in crate::oracle::canonical) fn recognize_outcome_connector_after(
    cursor: &mut OracleTokenCursor<'_>,
    slot: ActionResultSlot,
) -> MachineResult<PerformanceOutcome> {
    let mut environment = installed_binding_environment(cursor);
    environment.action_result = Some(slot);
    with_installed_environment(cursor, environment, recognize_outcome_connector)
}

/// Lexical lookahead for `that number`.
pub(in crate::oracle::canonical) fn prior_number_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("number"))
}

/// `that number`: the number the enclosing frame already read (a power the
/// toughness reuses). An absent binding fails; it never becomes a literal.
pub(in crate::oracle::canonical) fn recognize_prior_number_reference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.prior-number-anaphor.demonstrative");
    cursor.consume_phrase(&["that", "number"])?;
    cursor.enter("numeric.prior-number-anaphor.resolve");
    installed_binding_environment(cursor)
        .number
        .ok_or_else(|| cursor.fail("a prior numeric-expression binding for `that number`"))
}

/// Reads with `number` as the environment's prior number.
pub(in crate::oracle::canonical) fn with_prior_number<T>(
    cursor: &mut OracleTokenCursor<'_>,
    number: NumericExpression,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.number = Some(number);
    with_installed_environment(cursor, environment, read)
}

/// A player named through the environment, never a new declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum BoundPlayerReference {
    /// `that player` after an earlier `target player` of the same program.
    Bound(PlayerBinding),
    /// `that player` / `defending player`: the player the event records.
    EventPlayer,
    /// `its controller` / `that NOUN's owner` (CR 108.3, 109.4).
    ObjectRelation {
        relation: ObjectPlayerRelation,
        object: PermanentEffectReference,
    },
    /// `that spell's controller`: the controller of the spell the cast
    /// record binds (CR 110.2), while it is on the stack, else its caster.
    EventSpellController,
    /// `defending player` in a static combat restriction: the defending
    /// player of the combat the restriction is checked for (CR 506.2,
    /// 508.1c, 509.1b). Only a condition of that frame reads it.
    DefendingPlayer,
    /// A distributive `they` / `that player` inside an operand of an action
    /// whose player slot names it (`BindingEnvironment::acting_player`):
    /// the player who loses the life, draws, or is dealt the damage, each
    /// member of a population in turn. The lowering substitutes that slot.
    ActingPlayer,
    /// `that source's controller` (CR 120.1, 603.2): the player who
    /// controlled the source of the damage the event records.
    DamageSourceController,
    /// `their` after `enchanted player VERBs` (CR 303.4): the player the
    /// source Aura is attached to.
    EnchantedPlayer,
}

impl BoundPlayerReference {
    /// The effect-subject form of the reference; a spell's controller has no
    /// effect-subject lowering yet.
    pub(in crate::oracle::canonical) fn into_effect_subject(self) -> Option<PlayerEffectSubject> {
        match self {
            Self::Bound(binding) => Some(PlayerEffectSubject::Bound(binding)),
            Self::EventPlayer => Some(PlayerEffectSubject::EventPlayer),
            Self::ObjectRelation { relation, object } => {
                Some(PlayerEffectSubject::ObjectRelation { relation, object })
            }
            Self::EventSpellController
            | Self::DefendingPlayer
            | Self::ActingPlayer
            | Self::DamageSourceController
            | Self::EnchantedPlayer => None,
        }
    }
}

fn player_relation(raw: &str) -> Option<ObjectPlayerRelation> {
    if raw.eq_ignore_ascii_case("controller") {
        Some(ObjectPlayerRelation::Controller)
    } else if raw.eq_ignore_ascii_case("owner") {
        Some(ObjectPlayerRelation::Owner)
    } else {
        None
    }
}

/// A registered card type or object domain nominal (`creature`, `land`,
/// `permanent`, `spell`), read from a bare or possessive surface.
fn registered_nominal(surface: &str) -> Option<TargetNominal> {
    match lookup_object_selector_lexeme(surface) {
        Some(CharacteristicLexeme::CardType(value)) => Some(TargetNominal::CardType(value)),
        Some(CharacteristicLexeme::ObjectDomain(value)) => Some(TargetNominal::Domain(value)),
        _ => None,
    }
}

/// Whether the demonstrative nominal `raw` (`creature`, `creature's`,
/// `permanent`, `token`) names a member of a collection of `predicate`: a
/// nominal the predicate guarantees, or `permanent` for any battlefield
/// collection.
pub(in crate::oracle::canonical) fn member_nominal_names(
    raw: &str,
    predicate: &ObjectPredicate,
) -> bool {
    // `For each creature token you control, create a token that's a copy of
    // that token` (CR 111.1): the query itself describes a token.
    if token_nominal_number(raw) == Some(GrammaticalNumber::Singular) {
        return predicate_describes_token(predicate);
    }
    registered_nominal(raw)
        .or_else(|| possessive_nominal(raw))
        .is_some_and(|nominal| {
            nominal == TargetNominal::Domain(ObjectKind::Permanent)
                || predicate_names_nominal(predicate, nominal)
        })
}

/// The registered nominal of a `this NOUN` source surface at the cursor
/// (`this creature`), before it is read. Lexical lookahead only.
pub(in crate::oracle::canonical) fn this_object_nominal_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<TargetNominal> {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        .then(|| {
            cursor
                .token_slice(cursor.position() + 1, cursor.position() + 2)
                .first()
                .filter(|token| token.token_type != "possessiveTypeWord")
                .and_then(|token| registered_nominal(&token.raw))
        })
        .flatten()
}

fn possessive_base(raw: &str) -> Option<String> {
    let normalized = raw.to_ascii_lowercase();
    normalized
        .strip_suffix("'s")
        .or_else(|| normalized.strip_suffix("\u{2019}s"))
        .map(str::to_string)
}

/// The registered nominal of a possessive word (`creature's`, `spell’s`):
/// the one genitive-nominal reader every reference child shares.
pub(in crate::oracle::canonical) fn possessive_nominal(raw: &str) -> Option<TargetNominal> {
    possessive_base(raw).and_then(|surface| registered_nominal(&surface))
}

pub(in crate::oracle::canonical) fn defending_player_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("defending"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("player"))
}

fn that_player_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("player"))
        || definite_player_anaphor_starts(cursor)
}

/// `the player` as a complete noun phrase (CR 608.2c): the definite
/// restatement of the player `that player` names. A following relative or
/// qualifier (`the player who ...`, `the player with the most life`, `the
/// player to your left`) describes a new player and is not this anaphor.
fn definite_player_anaphor_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    const DESCRIPTION_CONTINUATIONS: [&str; 14] = [
        "who",
        "whose",
        "whom",
        "with",
        "that",
        "to",
        "on",
        "in",
        "of",
        "chosen",
        "named",
        "attacking",
        "being",
        "controlling",
    ];
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("player"))
        && !cursor.peek_ahead(2).is_some_and(|raw| {
            DESCRIPTION_CONTINUATIONS
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word))
        })
}

/// Bounded lexical head over tokens: `its controller|owner` or `that NOUN's
/// controller|owner`, with its token length and relation. It proves no
/// binding; the resolver below does.
pub(in crate::oracle::canonical) fn object_related_player_head(
    tokens: &[RecognizedEntity],
) -> Option<(usize, ObjectPlayerRelation)> {
    let raw = |index: usize| tokens.get(index).map(|token| token.raw.as_str());
    let first = raw(0)?;
    if first.eq_ignore_ascii_case("its") {
        return player_relation(raw(1)?).map(|relation| (2, relation));
    }
    // `this creature's owner`, `this Aura's controller`: the genitive of
    // the source itself (CR 109.2, 205.3).
    if first.eq_ignore_ascii_case("this") && super::reference::possessive_source_noun(raw(1)?) {
        return player_relation(raw(2)?).map(|relation| (3, relation));
    }
    // `enchanted creature's owner`, `equipped creature's controller`: the
    // genitive of the permanent the source is attached to (CR 301.5a,
    // 303.4a).
    if (first.eq_ignore_ascii_case("enchanted") || first.eq_ignore_ascii_case("equipped"))
        && super::genitive_base(raw(1)?).is_some()
    {
        return player_relation(raw(2)?).map(|relation| (3, relation));
    }
    // `that land's controller`, or the definite `the land's controller`,
    // which names the same antecedent (`recognize_definite_object_reference`).
    if (first.eq_ignore_ascii_case("that") || first.eq_ignore_ascii_case("the"))
        && tokens
            .get(1)
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
    {
        return player_relation(raw(2)?).map(|relation| (3, relation));
    }
    None
}

/// The token length of an object-related player head at the cursor.
pub(in crate::oracle::canonical) fn object_related_player_head_length(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    object_related_player_head(cursor.token_slice(cursor.position(), cursor.position() + 3))
        .map(|(length, _)| length)
}

/// Lexical lookahead for any player reference this resolver owns.
pub(in crate::oracle::canonical) fn bound_player_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    defending_player_starts(cursor)
        || that_player_starts(cursor)
        || object_related_player_head_length(cursor).is_some()
}

/// Resolves `defending player`, `that player`, `its controller|owner` and
/// `that NOUN's controller|owner` against the environment.
pub(in crate::oracle::canonical) fn recognize_bound_player_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<BoundPlayerReference> {
    if defending_player_starts(cursor) {
        if environment.frame.attacked_player_amount {
            cursor.enter("player-subject.defending-player");
            cursor.consume_phrase(&["defending", "player"])?;
            cursor.enter("player-subject.complete");
            return Ok(BoundPlayerReference::DefendingPlayer);
        }
        return recognize_defending_player(cursor, environment.frame.defending_player);
    }
    if that_player_starts(cursor) {
        return recognize_that_player(cursor, environment);
    }
    // Without a lexical object antecedent or an event subject, `its
    // controller|owner` in a clause's argument names that clause's singular
    // subject (`enchanted creature deals 1 damage to its owner`), as a
    // possessive `its` does. An event subject keeps its own reading.
    // The member of a distributive subject (`Each creature deals 1 damage
    // to its controller`) is the nearest antecedent of its own clause's
    // possessive, before any earlier program object (CR 608.2c).
    let distributive = environment.distributive_subject && environment.subject.is_some();
    let subject = ((environment.object.is_none() || distributive)
        && environment
            .frame
            .event_object
            .as_ref()
            .is_none_or(|slot| !slot.subject))
    .then_some(environment.subject)
    .flatten()
    .filter(|reference| singular_reference(*reference))
    .map(|reference| ObjectSubjectAntecedent {
        reference,
        selector: None,
    });
    let antecedent = if distributive {
        subject.as_ref().or(environment.object.as_ref())
    } else {
        environment.object.as_ref().or(subject.as_ref())
    };
    recognize_object_related_player(
        cursor,
        antecedent,
        environment.frame.event_object.as_ref(),
        environment.frame.event_spell,
    )
}

/// `defending player` in an attack trigger (CR 506.2): the attacked player
/// the event records. Elsewhere it has no binding and fails explicitly.
pub(in crate::oracle::canonical) fn recognize_defending_player(
    cursor: &mut OracleTokenCursor<'_>,
    available: bool,
) -> MachineResult<BoundPlayerReference> {
    cursor.enter("player-subject.defending-player");
    let first = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("`defending player`"))?;
    cursor.consume_phrase(&["defending", "player"])?;
    if !available {
        return Err(cursor.fail_with_span(
            "an attack trigger event that records the defending player",
            first.index,
            first.span_start,
            first.span_end,
            first.raw,
        ));
    }
    cursor.enter("player-subject.complete");
    Ok(BoundPlayerReference::EventPlayer)
}

/// Lexical lookahead for the player subject of a condition (`that player`,
/// `defending player`).
pub(in crate::oracle::canonical) fn condition_player_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    defending_player_starts(cursor) || that_player_starts(cursor)
}

/// `that player` / `defending player` as the subject of a condition: the
/// one resolver of a condition's bound player. In an attack or block
/// trigger the defending player is the player the event records; in a
/// static combat restriction it is the defending player of the combat the
/// restriction is checked for. Anywhere else it fails explicitly.
pub(in crate::oracle::canonical) fn recognize_condition_player_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<BoundPlayerReference> {
    if !defending_player_starts(cursor) {
        return recognize_that_player(cursor, environment);
    }
    if environment.frame.combat_defending_player && !environment.frame.defending_player {
        cursor.enter("player-subject.defending-player");
        cursor.consume_phrase(&["defending", "player"])?;
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::DefendingPlayer);
    }
    recognize_defending_player(cursor, environment.frame.defending_player)
}

/// Reads with the static combat-restriction frame installed: a condition
/// may name the defending player of the combat being checked.
pub(in crate::oracle::canonical) fn with_combat_defending_player<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.frame.combat_defending_player = true;
    with_installed_environment(cursor, environment, read)
}

/// Reads a static ability of a source attached as `role` proves:
/// `enchanted|equipped NOUN` names the permanent it is attached to.
pub(in crate::oracle::canonical) fn with_attached_source<T>(
    cursor: &mut OracleTokenCursor<'_>,
    role: Option<AttachedObjectRole>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    if role.is_none() {
        return read(cursor);
    }
    let mut environment = installed_binding_environment(cursor);
    environment.source_attachment = role;
    with_installed_environment(cursor, environment, read)
}

/// Reads the amount of a static change of the source's own power or
/// toughness: `defending player` in it is the player the source attacks.
pub(in crate::oracle::canonical) fn with_attacked_player_amount<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.frame.attacked_player_amount = true;
    with_installed_environment(cursor, environment, read)
}

/// True when an atom of `condition` reads the defending player of a
/// combat (a static combat restriction checks it per combat).
pub(in crate::oracle::canonical) fn condition_reads_defending_player(
    condition: &super::ConditionNode,
) -> bool {
    match condition {
        super::BooleanConditionNode::Atom(super::ConditionAtom::Compare(comparison)) => {
            comparison.subject == super::ConditionPlayerSubject::DefendingPlayer
        }
        super::BooleanConditionNode::Atom(_) => false,
        super::BooleanConditionNode::Not(inner) => condition_reads_defending_player(inner),
        super::BooleanConditionNode::And(operands) | super::BooleanConditionNode::Or(operands) => {
            operands.iter().any(condition_reads_defending_player)
        }
    }
}

/// `that player`: the exact earlier player binding of the program, or,
/// without one, the player of a triggering event that names one. It never
/// opens a new target declaration.
pub(in crate::oracle::canonical) fn recognize_that_player(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<BoundPlayerReference> {
    let first = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("`that player`"))?;
    cursor.enter("player-subject.bound.reference");
    if definite_player_anaphor_starts(cursor) {
        cursor.consume_phrase(&["the", "player"])?;
    } else {
        cursor.consume_phrase(&["that", "player"])?;
    }
    cursor.enter("player-subject.bound.resolve");
    // The latest lexical declaration wins (CR 608.2c): a target that admits
    // a player, unless a player declared later, or the payer of a later
    // `unless` frame, is the program's antecedent.
    if let Some(target) = environment.player_target.as_ref().filter(|target| {
        environment
            .player
            .is_none_or(|player| target.binding.effect_index > player.0)
            && environment
                .unless_payer
                .is_none_or(|payer| target.binding.effect_index >= payer.first_effect)
    }) {
        return recognize_player_target_reference(cursor, target);
    }
    if disjunctive_controller_follows(cursor) {
        // `deals 3 damage to any target. Then that player or that
        // permanent's controller may ...`: the declared any-target slot
        // (CR 115.4), unless a player declared later is nearer (CR 608.2c).
        if let Some(target) = environment
            .declared_target
            .as_ref()
            .filter(|target| {
                target.selector == TargetSelector::Any
                    && environment
                        .player
                        .is_none_or(|player| target.binding.effect_index > player.0)
                    && environment
                        .unless_payer
                        .is_none_or(|payer| target.binding.effect_index >= payer.first_effect)
            })
            .map(|target| PlayerTargetAntecedent {
                binding: target.binding,
                selector: target.selector.clone(),
            })
        {
            return recognize_player_target_reference(cursor, &target);
        }
        cursor.enter("player-subject.bound.disjunction");
        return Err(cursor.fail(
            "a declared target that may be a player or a permanent for `that player or that NOUN's controller`",
        ));
    }
    // `Counter target spell unless its controller pays {1}. That player
    // discards a card.`: the payer the `unless` frame named (CR 118.12),
    // unless a player declared after that frame is nearer.
    if let Some(payer) = environment.unless_payer.filter(|payer| {
        environment
            .player
            .is_none_or(|player| player.0 < payer.first_effect)
    }) {
        cursor.enter("player-subject.unless-payer");
        cursor.enter("player-subject.complete");
        return Ok(payer.payer);
    }
    if let Some(binding) = environment.player {
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::Bound(binding));
    }
    if environment.frame.event_player {
        cursor.enter("player-subject.event-player");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::EventPlayer);
    }
    if let Some(holder) = graveyard_holder_player(environment) {
        cursor.enter("player-subject.graveyard-holder");
        cursor.enter("player-subject.complete");
        return Ok(holder);
    }
    // `Destroy target creature an opponent controls. That player loses 3
    // life.` / `Whenever a creature an opponent controls dies, that player
    // ...`: the other player the object's controller relation named.
    if let Some(object) = controlled_object_player(environment)
        .or_else(|| {
            // `Target creature an opponent controls deals damage equal to its
            // power to that player.`: the clause subject this action declared
            // among another player's permanents names its controller.
            environment
                .subject_declaration
                .as_ref()
                .filter(|declared| environment.subject == Some(declared.reference))
                .and_then(other_player_controlled_antecedent)
        })
        .or_else(|| other_player_declared_target(environment))
    {
        cursor.enter("player-subject.object-controller");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation: ObjectPlayerRelation::Controller,
            object,
        });
    }
    // `Whenever a permanent an opponent owns enters under your control,
    // they ...`: the other player the object's ownership relation named.
    if let Some(object) = other_player_owned_event_object(environment) {
        cursor.enter("player-subject.object-owner");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation: ObjectPlayerRelation::Owner,
            object,
        });
    }
    // `deals damage to each player equal to the number of lands that player
    // controls`: the player of the action whose operand is being read.
    if environment.acting_player {
        cursor.enter("player-subject.acting-player");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ActingPlayer);
    }
    // `if defending player controls no Walls, it deals 2 damage to each
    // creature without flying that player controls`: the defending player
    // the attack record binds, restated after the ability wrote it
    // (CR 506.2, 608.2c).
    if environment.frame.defending_player
        && (environment.frame.defending_player_written
            || defending_player_written_before(cursor, first.index))
    {
        cursor.enter("player-subject.defending-player-restated");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::EventPlayer);
    }
    // `Creatures target player controls don't untap during that player's
    // next untap step.` / `deals damage equal to the number of cards in
    // target player's hand to that player`: the player target a query
    // possessor of the action being read declared (CR 115.1, 608.2c). The
    // declaration is recorded under this action's binding
    // (`declare_embedded_player_targets`); the lowering refuses the
    // reference when this action declared no such player.
    if let Some(effect_index) = environment
        .effect_index
        .filter(|_| embedded_player_target_written_before(cursor, first.index))
    {
        cursor.enter("player-subject.embedded-declared-player");
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::Bound(PlayerBinding(effect_index)));
    }
    Err(cursor.fail_with_span(
        "a prior player binding for `that player`",
        first.index,
        first.span_start,
        first.span_end,
        first.raw,
    ))
}

/// The player whose graveyard the triggering event put its one object into
/// (`FrameBindings::graveyard_holder`, CR 400.3, 404.1): the owner of the
/// departed event permanent, read as last known information (CR 603.10a),
/// else the owner of the arriving card, whom its record names as the
/// triggering player. An event object with a controller relation of its own
/// (`a creature an opponent controls`) is named by that relation instead.
fn graveyard_holder_player(environment: &BindingEnvironment) -> Option<BoundPlayerReference> {
    if !environment.frame.graveyard_holder {
        return None;
    }
    match environment.frame.event_object.as_ref() {
        Some(slot) if slot.controller.is_some() => None,
        Some(slot)
            if slot.departed
                && slot.reference
                    == PermanentEffectReference::Observed(
                        TypedObservedEventObject::EventPermanent,
                    ) =>
        {
            Some(BoundPlayerReference::ObjectRelation {
                relation: ObjectPlayerRelation::Owner,
                object: slot.reference,
            })
        }
        Some(_) => None,
        None => (environment.frame.event_card == Some(CardZoneName::Graveyard))
            .then_some(BoundPlayerReference::EventPlayer),
    }
}

/// True when the ability wrote `defending player` (or its possessive)
/// outside a quoted ability before the token `end`: the lexical antecedent
/// a later `that player` restates. It proves no binding; the caller checks
/// that the frame records the defending player. `end` is an ability token
/// index; a windowed cursor keeps those indices on its tokens.
pub(in crate::oracle::canonical) fn defending_player_written_before(
    cursor: &OracleTokenCursor<'_>,
    end: usize,
) -> bool {
    let mut quoted = false;
    let mut previous_defending = false;
    for token in cursor
        .token_slice(0, usize::MAX)
        .iter()
        .take_while(|token| token.index < end)
    {
        let raw = token.raw.as_str();
        match raw {
            "\"" => quoted = !quoted,
            "\u{201C}" => quoted = true,
            "\u{201D}" => quoted = false,
            _ => {}
        }
        if !quoted
            && previous_defending
            && (raw.eq_ignore_ascii_case("player")
                || possessive_base(raw).is_some_and(|base| base.eq_ignore_ascii_case("player")))
        {
            return true;
        }
        previous_defending = !quoted && raw.eq_ignore_ascii_case("defending");
    }
    false
}

/// True when the sentence being read wrote a query possessor that declares
/// a player target (`target player|opponent controls`, `target player's`,
/// `target opponent's`) outside a quoted ability before the token `end`.
/// It proves no binding: the action's lowering checks that it declared
/// that player (`resolve_bound_player_anchors`).
fn embedded_player_target_written_before(cursor: &OracleTokenCursor<'_>, end: usize) -> bool {
    let tokens = cursor.token_slice(0, usize::MAX);
    let mut quoted = false;
    let mut found = false;
    for (position, token) in tokens.iter().enumerate() {
        if token.index >= end {
            break;
        }
        let raw = token.raw.as_str();
        match raw {
            "\"" => quoted = !quoted,
            "\u{201C}" => quoted = true,
            "\u{201D}" => quoted = false,
            "." => found = false,
            _ => {}
        }
        if quoted || !raw.eq_ignore_ascii_case("target") {
            continue;
        }
        let Some(next) = tokens.get(position + 1) else {
            continue;
        };
        let names_player = |word: &str| {
            word.eq_ignore_ascii_case("player") || word.eq_ignore_ascii_case("opponent")
        };
        let possessive = possessive_base(&next.raw).is_some_and(|base| names_player(&base));
        let controls = names_player(&next.raw)
            && tokens.get(position + 2).is_some_and(|verb| {
                verb.raw.eq_ignore_ascii_case("controls")
                    || verb.raw.eq_ignore_ascii_case("control")
            });
        if possessive || controls {
            found = true;
        }
    }
    found
}

/// Lexical lookahead after `that player`: `or that NOUN's controller`.
fn disjunctive_controller_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .token_slice(cursor.position() + 2, cursor.position() + 3)
            .first()
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
        && cursor
            .peek_ahead(3)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("controller"))
}

/// `that player` naming a declared target that admits a player, after
/// `that player` was read. A player-only selector (`target player`,
/// `target opponent`) is named by `that player` alone; a selector that also
/// admits permanents (`target player or planeswalker`) is named only by the
/// disjunction `that player or that NOUN's controller` whose nominal names
/// every permanent branch (CR 109.4); `any target` only by `that player or
/// that permanent's controller` (CR 115.4). Either is the controller
/// relation of the declared object: the player itself, or the permanent's
/// controller.
fn recognize_player_target_reference(
    cursor: &mut OracleTokenCursor<'_>,
    target: &PlayerTargetAntecedent,
) -> MachineResult<BoundPlayerReference> {
    let reference = BoundPlayerReference::ObjectRelation {
        relation: ObjectPlayerRelation::Controller,
        object: PermanentEffectReference::Target(target.binding),
    };
    let branches = match &target.selector {
        TargetSelector::Player(_) => {
            cursor.enter("player-subject.bound.disjunction");
            cursor.require(
                !disjunctive_controller_follows(cursor),
                "a declared target that may be a permanent for `that player or that NOUN's controller`",
            )?;
            cursor.enter("player-subject.complete");
            return Ok(reference);
        }
        TargetSelector::Union(branches) => Some(branches),
        // `any target` (CR 115.4): a creature, a player, a planeswalker or a
        // battle; only `permanent` names every permanent alternative.
        TargetSelector::Any => None,
        _ => {
            return Err(cursor.fail("a declared target that may be a player for `that player`"));
        }
    };
    cursor.enter("player-subject.bound.disjunction");
    cursor.require(
        disjunctive_controller_follows(cursor),
        "`that player or that NOUN's controller` for a target that may be a player or a permanent",
    )?;
    cursor.consume_phrase(&["or", "that"])?;
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    cursor.consume("controller")?;
    cursor.enter("player-subject.bound.disjunction.branches");
    let named = match branches {
        Some(branches) => branches.iter().all(|branch| {
            matches!(branch, TargetSelector::Player(_))
                || selector_names_nominals(branch, &[nominal])
        }),
        None => nominal == TargetNominal::Domain(ObjectKind::Permanent),
    };
    cursor.require(
        named,
        "a nominal naming every permanent alternative of the declared target",
    )?;
    cursor.enter("player-subject.complete");
    Ok(reference)
}

/// A controller relation that names a player other than the ability's
/// controller (`an opponent controls`, `you don't control`).
fn names_other_player(scope: super::ObjectControllerScope) -> bool {
    matches!(
        scope,
        super::ObjectControllerScope::NotAbilityController
            | super::ObjectControllerScope::OpponentOfAbilityController
    )
}

/// The singular object whose controller relation named another player:
/// the program's antecedent declared `target NOUN an opponent controls`,
/// else the event's object written `a NOUN an opponent controls`. Its
/// controller, live or as last known information, is `that player`.
fn controlled_object_player(environment: &BindingEnvironment) -> Option<PermanentEffectReference> {
    let event = environment
        .frame
        .event_object
        .as_ref()
        .filter(|slot| {
            slot.controller.is_some_and(names_other_player) && relation_supported(slot.reference)
        })
        .map(|slot| slot.reference);
    let Some(antecedent) = environment.object.as_ref() else {
        return event;
    };
    other_player_controlled_antecedent(antecedent).or_else(|| {
        // The lexical antecedent is the event's own object (`it` after `a
        // land an opponent controls enters`).
        event.filter(|reference| *reference == antecedent.reference)
    })
}

/// The event's object written `a NOUN an opponent owns` or `a NOUN you
/// don't own` (CR 108.3), when no controller relation names another player:
/// its owner is `that player`. Another object named since is nearer.
fn other_player_owned_event_object(
    environment: &BindingEnvironment,
) -> Option<PermanentEffectReference> {
    fn owned_by_another(predicate: &ObjectPredicate) -> bool {
        match predicate {
            ObjectPredicate::OwnedByAbilityController { negated } => *negated,
            ObjectPredicate::Intersection(operands) => operands.iter().any(owned_by_another),
            ObjectPredicate::Union(branches) => {
                !branches.is_empty() && branches.iter().all(owned_by_another)
            }
            _ => false,
        }
    }
    let slot = environment.frame.event_object.as_ref()?;
    let nearest = environment
        .object
        .as_ref()
        .is_none_or(|antecedent| antecedent.reference == slot.reference);
    (nearest
        && slot.subject
        && !slot.controller.is_some_and(names_other_player)
        && relation_supported(slot.reference)
        && owned_by_another(&slot.predicate))
    .then_some(slot.reference)
}

/// The program's singular declared target that is no battlefield permanent
/// (`Choose target noncreature spell an opponent controls. That player may
/// exile it.`, CR 115.1, 110.2), when its selector names another player as
/// its controller: that controller is the player `that player` names. Read
/// only without a singular permanent antecedent, which is nearer.
fn other_player_declared_target(
    environment: &BindingEnvironment,
) -> Option<PermanentEffectReference> {
    if environment.object.is_some() {
        return None;
    }
    let declared = environment.declared_target.as_ref()?;
    match &declared.selector {
        TargetSelector::ControlledObject { controller, .. } if names_other_player(*controller) => {
            Some(PermanentEffectReference::Target(declared.binding))
        }
        _ => None,
    }
}

/// The one reader of a singular object antecedent declared among the
/// permanents another player controls (`target creature an opponent
/// controls`, `... you don't control`, CR 109.4): its controller is the
/// player `that player` names. Shared by the binding environment and the
/// clause layer's performer slot.
pub(in crate::oracle::canonical) fn other_player_controlled_antecedent(
    antecedent: &ObjectSubjectAntecedent,
) -> Option<PermanentEffectReference> {
    match antecedent.selector.as_ref() {
        Some(TargetSelector::ControlledObject { controller, .. })
            if names_other_player(*controller)
                && singular_reference(antecedent.reference)
                && relation_supported(antecedent.reference) =>
        {
            Some(antecedent.reference)
        }
        _ => None,
    }
}

/// `its controller|owner` / `that NOUN's controller|owner` (CR 108.3,
/// 109.4). The object is the environment's antecedent; a nominal must follow
/// from the selector that declared that target. Nothing is guessed.
pub(in crate::oracle::canonical) fn recognize_object_related_player(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&ObjectSubjectAntecedent>,
    event_object: Option<&EventObjectSlot>,
    event_spell: bool,
) -> MachineResult<BoundPlayerReference> {
    cursor.enter("player-subject.object-relation");
    let first = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("`its` or `that NOUN's`"))?;
    // `this creature's owner|controller`: the source's own player, never
    // an antecedent's (CR 108.3, 109.4).
    if first.raw.eq_ignore_ascii_case("this") {
        let source = super::reference::recognize_possessive_source_reference(cursor)?;
        cursor.enter("player-subject.object-relation.relation");
        let relation = cursor
            .peek()
            .and_then(player_relation)
            .ok_or_else(|| cursor.fail("`controller` or `owner`"))?;
        cursor.advance_to(cursor.position() + 1)?;
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation,
            object: PermanentEffectReference::Source(source),
        });
    }
    // `enchanted creature's owner|controller`: the player of the permanent
    // the source is attached to, never an antecedent's.
    if super::reference::attached_object_reference_starts(cursor) {
        let attachment = installed_binding_environment(cursor).source_attachment;
        let role =
            super::reference::recognize_possessive_attached_object_reference(cursor, attachment)?;
        cursor.enter("player-subject.object-relation.relation");
        let relation = cursor
            .peek()
            .and_then(player_relation)
            .ok_or_else(|| cursor.fail("`controller` or `owner`"))?;
        cursor.advance_to(cursor.position() + 1)?;
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation,
            object: PermanentEffectReference::Attached(role),
        });
    }
    let nominal = if first.raw.eq_ignore_ascii_case("its") {
        cursor.consume("its")?;
        None
    } else {
        cursor.consume(if first.raw.eq_ignore_ascii_case("the") {
            "the"
        } else {
            "that"
        })?;
        cursor.enter("player-subject.object-relation.nominal");
        let possessive = cursor.consume_type("possessiveTypeWord")?;
        let surface = possessive_base(&possessive.raw)
            .ok_or_else(|| cursor.fail("a possessive registered object nominal"))?;
        Some(
            registered_nominal(&surface)
                .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?,
        )
    };
    cursor.enter("player-subject.object-relation.relation");
    let relation = cursor
        .peek()
        .and_then(player_relation)
        .ok_or_else(|| cursor.fail("`controller` or `owner`"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("player-subject.object-relation.antecedent");
    // `that spell's controller`: the spell the cast record binds.
    if event_spell
        && nominal == Some(TargetNominal::Domain(super::ObjectKind::Spell))
        && relation == ObjectPlayerRelation::Controller
    {
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::EventSpellController);
    }
    // `that NOUN's`: a lexical antecedent with that nominal, else the event's
    // object when the event wrote that nominal for it.
    if let Some(nominal) = nominal
        && !antecedent.is_some_and(|antecedent| lexical_antecedent_implies(antecedent, nominal))
        && let Some(slot) = event_object.filter(|slot| slot.implies(nominal))
        && relation_supported(slot.reference)
    {
        // `that creature's controller sacrifices it`: the linked permanent
        // the possessive names is the antecedent of the predicate's pronoun,
        // not the leaving source (CR 607.2a).
        if slot.reference
            == PermanentEffectReference::Observed(TypedObservedEventObject::SourceLinkedPermanent)
        {
            publish_produced_antecedent(
                cursor,
                ObjectSubjectAntecedent {
                    reference: slot.reference,
                    selector: None,
                },
                ObjectProducer::PerformerPossessor,
            );
        }
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation,
            object: slot.reference,
        });
    }
    // `its controller` of a departed event subject (`a creature dies`): the
    // object is no permanent antecedent any more, but its last known
    // controller and owner still answer the relation (CR 608.2h).
    if nominal.is_none()
        && antecedent.is_none()
        && let Some(slot) = event_object.filter(|slot| slot.subject && slot.departed)
        && relation_supported(slot.reference)
    {
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation {
            relation,
            object: slot.reference,
        });
    }
    // No lexical antecedent proves the object: the object the frame binds
    // that the one shared reference resolver names (`player_subject.rs`).
    if let Some(object) =
        super::source_sacrifice::atomic_action::player_subject::unbound_relation_object(
            cursor, antecedent, nominal,
        )
    {
        cursor.enter("player-subject.complete");
        return Ok(BoundPlayerReference::ObjectRelation { relation, object });
    }
    let antecedent = antecedent.ok_or_else(|| {
        cursor.fail_with_span(
            "a preceding singular object binding for the possessive",
            first.index,
            first.span_start,
            first.span_end,
            first.raw.clone(),
        )
    })?;
    cursor.require(
        relation_supported(antecedent.reference),
        "a declared target, the source, its attached permanent or an event object as the possessive antecedent",
    )?;
    if let Some(nominal) = nominal {
        cursor.require(
            lexical_antecedent_implies(antecedent, nominal),
            "a nominal implied by the declared selector of the preceding target",
        )?;
    }
    cursor.enter("player-subject.complete");
    Ok(BoundPlayerReference::ObjectRelation {
        relation,
        object: antecedent.reference,
    })
}

/// The objects whose controller and owner the runtime reads, live or as
/// last known information: declared targets, the source, its attached
/// permanent, the record's permanent and the entering one.
fn relation_supported(reference: PermanentEffectReference) -> bool {
    match reference {
        PermanentEffectReference::Observed(observed) => matches!(
            observed,
            TypedObservedEventObject::EventPermanent
                | TypedObservedEventObject::EnteringPermanent
                // The other combatant of a block (`that creature's controller`
                // after `blocks a creature`): its player relations are read
                // like the event permanent's (`player_subject::relation_readable`).
                | TypedObservedEventObject::CombatCounterpart
                | TypedObservedEventObject::SourceLinkedPermanent
        ),
        // A set of declared targets has no single controller or owner.
        PermanentEffectReference::TargetSet(_) => false,
        // An action result's player relations are read only while it is
        // still a permanent; no last known controller is recorded for it.
        PermanentEffectReference::ActionResult(result) => result.permanent,
        _ => true,
    }
}

fn lexical_antecedent_implies(
    antecedent: &ObjectSubjectAntecedent,
    nominal: TargetNominal,
) -> bool {
    antecedent_names(antecedent, &[nominal])
        // The other combatant of a block is a creature whatever selector the
        // clause that bound it wrote (`deals 3 damage to that creature and 3
        // damage to that creature's controller`).
        || (antecedent.selector.is_none()
            && antecedent.reference
                == PermanentEffectReference::Observed(TypedObservedEventObject::CombatCounterpart)
            && nominal == TargetNominal::CardType(ObjectCardType::Creature))
}

/// The failure states of a reference read without any antecedent in its
/// lexical scope: a nominal or plural anaphor, a bound player, a possessive
/// player relation, a condition pronoun, a genitive property, or an
/// `instead` with no replaced sentence before it. Only these may be read
/// again in an enclosing scope (a labeled spell paragraph continuing the
/// paragraph before it, CR 207.2c, 608.2c); every other failure is the
/// reference's own.
pub(in crate::oracle::canonical) fn unresolved_antecedent_state(state: &str) -> bool {
    matches!(
        state,
        "permanent.subject.nominal-anaphor.antecedent"
            | "permanent.subject.object-set-anaphor.antecedent"
            | "player-subject.bound.resolve"
            | "player-subject.object-relation.antecedent"
            | "condition.sentence.object.antecedent"
            | "condition.sentence.object.card-antecedent"
            | "numeric.genitive.antecedent"
            | "condition.sentence.instead"
    )
}

/// Lexical lookahead for `it` / `that NOUN` (a registered nominal that is
/// not possessive) / `that SUBTYPE` (`that Sliver`, `that Equipment`). It
/// proves no binding.
pub(in crate::oracle::canonical) fn bound_object_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(super::reference::is_source_anaphor)
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
            && cursor
                .token_slice(cursor.position() + 1, cursor.position() + 2)
                .first()
                .is_some_and(|token| {
                    token.token_type != "possessiveTypeWord"
                        && registered_nominal(&token.raw).is_some()
                })
        || subtype_anaphor_starts(cursor)
}

/// The one subtype a singular noun names (`Sliver`, `Dragon`, `Equipment`,
/// CR 205.3): a creature subtype or a noncreature subtype written as Oracle
/// prints it, capitalized and not possessive. A card type or an object
/// domain is a registered nominal instead.
fn subtype_nominal_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<String> {
    let token = cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")?;
    if registered_nominal(&token.raw).is_some()
        || !token
            .raw
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_uppercase())
    {
        return None;
    }
    lookup_creature_subtype(&token.raw, AcceptedForms::SingularOnly)
        .map(|subtype| subtype.ir_name().to_string())
        .or_else(|| lookup_noncreature_subtype(&token.raw).map(str::to_string))
}

/// Lexical lookahead for `that SUBTYPE` (`that Sliver`, `That Dragon`): a
/// demonstrative whose head is a subtype noun. It proves no binding.
pub(in crate::oracle::canonical) fn subtype_anaphor_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && subtype_nominal_at(cursor, 1).is_some()
}

/// A predicate guarantees a subtype when it is that subtype, when one
/// operand of an intersection guarantees it (`target Dragon creature`), or
/// when every branch of a union does (CR 205.3).
fn predicate_guarantees_subtype(predicate: &ObjectPredicate, subtype: &str) -> bool {
    match predicate {
        ObjectPredicate::Subtype(name) => name.eq_ignore_ascii_case(subtype),
        ObjectPredicate::Intersection(operands) => operands
            .iter()
            .any(|operand| predicate_guarantees_subtype(operand, subtype)),
        ObjectPredicate::Union(operands) => {
            !operands.is_empty()
                && operands
                    .iter()
                    .all(|operand| predicate_guarantees_subtype(operand, subtype))
        }
        _ => false,
    }
}

/// The selector form of [`predicate_guarantees_subtype`].
fn selector_guarantees_subtype(selector: &TargetSelector, subtype: &str) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate_guarantees_subtype(predicate, subtype)
        }
        TargetSelector::Union(branches) => {
            !branches.is_empty()
                && branches
                    .iter()
                    .all(|branch| selector_guarantees_subtype(branch, subtype))
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
    }
}

/// The word width of a controller relation at `offset` that a definite
/// description restates from a declared target (`you control`, `you don't
/// control`, `an opponent controls`). Lexical lookahead only.
fn description_controller_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let word = |index: usize| {
        cursor
            .peek_ahead(offset + index)
            .map(str::to_ascii_lowercase)
    };
    match (word(0)?.as_str(), word(1).as_deref(), word(2).as_deref()) {
        ("you", Some("control"), _) => Some(2),
        ("you", Some("don't" | "don’t"), Some("control")) => Some(3),
        ("an", Some("opponent"), Some("controls")) => Some(3),
        _ => None,
    }
}

/// Lexical lookahead for a definite description of a declared target:
/// `the NOUN CONTROLLER` (`the creature you control`, `the creature you
/// don't control`, `the Knight an opponent controls`). It proves no
/// binding; `the token`, `the chosen creature` and `the exiled card` are
/// other readers' heads.
pub(in crate::oracle::canonical) fn definite_description_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
    {
        return false;
    }
    let head = cursor
        .token_slice(cursor.position() + 1, cursor.position() + 2)
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")
        .is_some_and(|token| {
            lookup_card_type(&token.raw, AcceptedForms::SingularOnly)
                .is_some_and(|card_type| card_type.is_permanent_type())
                || lookup_object_domain(&token.raw, AcceptedForms::SingularOnly)
                    == Some(ObjectKind::Permanent)
        })
        || subtype_nominal_at(cursor, 1).is_some();
    head && description_controller_width(cursor, 2).is_some()
}

/// The diagnostic of a definite description no declared target matches.
pub(in crate::oracle::canonical) const DEFINITE_DESCRIPTION_MISSING: &str =
    "a declared target of this program whose selector the definite description restates";

/// The diagnostic of a definite description several declared targets match.
pub(in crate::oracle::canonical) const DEFINITE_DESCRIPTION_AMBIGUOUS: &str = "exactly one declared target the definite description restates; several declared targets match it";

/// A declared selector the description `predicate` + `controller`
/// restates: the same controller relation, and a nominal the selector
/// guarantees (a card type, `permanent`, or a subtype).
fn selector_described_by(
    selector: &TargetSelector,
    predicate: &ObjectPredicate,
    controller: super::ObjectControllerScope,
) -> bool {
    let TargetSelector::ControlledObject {
        controller: declared,
        ..
    } = selector
    else {
        return false;
    };
    if *declared != controller {
        return false;
    }
    match predicate {
        ObjectPredicate::CardType(card_type) => {
            selector_names_nominals(selector, &[TargetNominal::CardType(*card_type)])
        }
        ObjectPredicate::ObjectKind(kind) => {
            selector_names_nominals(selector, &[TargetNominal::Domain(*kind)])
        }
        ObjectPredicate::Subtype(name) => selector_guarantees_subtype(selector, name),
        _ => false,
    }
}

/// The one resolver of a definite description of a declared target (`the
/// creature you control`, CR 608.2c): it restates the noun and the
/// controller relation of exactly one singular permanent target the
/// program declared (`Choose target creature you control and target
/// creature you don't control. The creature you control gets +2/+1`). It
/// never declares a target; a description no declared target matches, or
/// several match, keeps a distinct committed diagnostic.
pub(in crate::oracle::canonical) fn resolve_definite_description(
    environment: &BindingEnvironment,
    predicate: &ObjectPredicate,
    controller: super::ObjectControllerScope,
) -> Result<PermanentEffectReference, &'static str> {
    let mut matching = environment
        .declared_objects
        .iter()
        .filter(|declared| selector_described_by(&declared.selector, predicate, controller));
    let first = matching.next().ok_or(DEFINITE_DESCRIPTION_MISSING)?;
    if matching.next().is_some() {
        return Err(DEFINITE_DESCRIPTION_AMBIGUOUS);
    }
    Ok(PermanentEffectReference::Target(first.binding))
}

/// Reads `the NOUN CONTROLLER` (`definite_description_starts`) and resolves
/// it against the declared targets of the environment. The noun and the
/// relation are read by the shared object query; anything else it reads
/// (a qualifier, a second relation) is refused, never dropped.
pub(in crate::oracle::canonical) fn recognize_definite_description(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    cursor.enter("permanent.subject.definite-description");
    cursor.consume("the")?;
    let query = super::recognize_object_query(cursor)?;
    cursor.enter("permanent.subject.definite-description.query");
    let controller = query
        .controller
        .filter(|_| !query.exclude_source)
        .ok_or_else(|| {
            cursor.fail("a noun and a controller relation restating a declared target")
        })?;
    cursor.require(
        matches!(
            query.predicate,
            ObjectPredicate::CardType(_)
                | ObjectPredicate::ObjectKind(_)
                | ObjectPredicate::Subtype(_)
        ),
        "one noun restating a declared target's nominal",
    )?;
    cursor.enter("permanent.subject.nominal-anaphor.antecedent");
    // A missing and an ambiguous antecedent keep distinct expectations at
    // the one unresolved-antecedent state the clause parents commit (and a
    // labeled paragraph may read again in its enclosing spell, CR 207.2c).
    resolve_definite_description(environment, &query.predicate, controller)
        .map_err(|expected| cursor.fail(expected))
}

/// The diagnostic of `that SUBTYPE` whose antecedents do not guarantee it.
pub(in crate::oracle::canonical) const SUBTYPE_ANAPHOR_MISSING: &str = "a preceding object whose declared selector, selection or event predicate guarantees this subtype";

/// The one resolver of a subtype anaphor (`that Sliver`, `That Dragon gains
/// haste`, CR 205.3, 608.2c): the same antecedents, in the same order, as a
/// nominal anaphor (`resolve_nominal_antecedent`), each named only when the
/// selector or predicate that declared, selected or recorded it guarantees
/// the subtype. A subtype the antecedents do not guarantee (`that Dragon`
/// after `target creature`) is a committed diagnostic; nothing is guessed.
pub(in crate::oracle::canonical) fn resolve_subtype_antecedent(
    environment: &BindingEnvironment,
    subtype: &str,
    departed_readable: bool,
) -> Result<PermanentEffectReference, &'static str> {
    let lexical = environment.object.as_ref().filter(|antecedent| {
        singular_reference(antecedent.reference)
            && antecedent
                .selector
                .as_ref()
                .is_some_and(|selector| selector_guarantees_subtype(selector, subtype))
    });
    if let Some(result) = environment.result_object.as_ref().filter(|result| {
        result.number == GrammaticalNumber::Singular
            && selector_guarantees_subtype(&result.selector, subtype)
    }) && !lexical.is_some_and(|antecedent| {
        matches!(
            antecedent.reference,
            PermanentEffectReference::Target(binding)
                if binding.effect_index > result.reference.effect_index
        )
    }) {
        return if result.reference.permanent || departed_readable {
            Ok(result.permanent_reference())
        } else {
            Err(DEPARTED_ACTION_RESULT_OPERAND)
        };
    }
    if let Some(antecedent) = lexical {
        return Ok(antecedent.reference);
    }
    if let Some(slot) = environment
        .frame
        .event_object
        .as_ref()
        .filter(|slot| predicate_guarantees_subtype(&slot.predicate, subtype))
    {
        if slot.departed && !departed_readable {
            return Err(
                "a permanent for the nominal anaphor; the event's object left the battlefield",
            );
        }
        return Ok(slot.reference);
    }
    // `Whenever this creature blocks a Goblin, destroy that Goblin`: the
    // other combatant the block event recorded, with the predicate the
    // event wrote for it (CR 509.1, 608.2c).
    if environment.frame.combat_counterpart
        && !environment.local_object_scope
        && environment
            .frame
            .combat_counterpart_predicate
            .as_ref()
            .is_some_and(|predicate| predicate_guarantees_subtype(predicate, subtype))
    {
        return Ok(PermanentEffectReference::Observed(
            TypedObservedEventObject::CombatCounterpart,
        ));
    }
    if departed_readable
        && environment.object.is_none()
        && let Some(target) = environment
            .declared_target
            .as_ref()
            .filter(|target| selector_guarantees_subtype(&target.selector, subtype))
    {
        return Ok(PermanentEffectReference::Target(target.binding));
    }
    // `Create a 1/1 black Rat creature token. ... that Rat`: the one token
    // the preceding creation made, with the subtypes it was created with.
    if let Some(set) = environment.objects.as_ref()
        && set.number == GrammaticalNumber::Singular
        && let Some(reference) = set.denotes.bound()
        && set
            .selector
            .as_ref()
            .is_some_and(|selector| selector_guarantees_subtype(selector, subtype))
    {
        return Ok(reference);
    }
    // `Choose target creature you control and target Equipment. Gain
    // control of that Equipment`, `Gain control of target Equipment, then
    // create a ... token and attach that Equipment to it`: the one singular
    // permanent target the program declared whose selector guarantees the
    // subtype (targets are declared for the whole ability, CR 601.2c); two
    // such targets are ambiguous, never ordered (CR 608.2c).
    let mut declared = environment
        .declared_objects
        .iter()
        .filter(|declared| selector_guarantees_subtype(&declared.selector, subtype));
    if let Some(first) = declared.next() {
        if declared.next().is_some() {
            return Err(DECLARED_ANTECEDENT_AMBIGUOUS);
        }
        return Ok(PermanentEffectReference::Target(first.binding));
    }
    // `you may put a +1/+1 counter on target Sliver. If you do, that Sliver
    // ...`: the one permanent the outcome's producing instruction declared.
    if let Some(target) = environment
        .frame
        .prior_step_target
        .as_ref()
        .filter(|target| selector_guarantees_subtype(&target.selector, subtype))
    {
        return Ok(PermanentEffectReference::Target(target.binding));
    }
    Err(SUBTYPE_ANAPHOR_MISSING)
}

/// The subtype heads a predicate guarantees (`Equipment` of `another
/// Equipment you control`, CR 205.3): every `Subtype` atom of the
/// predicate or of one operand of its intersection.
fn guaranteed_subtypes(predicate: &ObjectPredicate) -> Vec<String> {
    match predicate {
        ObjectPredicate::Subtype(name) => vec![name.clone()],
        ObjectPredicate::Intersection(operands) => {
            operands.iter().flat_map(guaranteed_subtypes).collect()
        }
        _ => Vec::new(),
    }
}

/// The subtype a source branch written by name (`Hammer of Nazahn or
/// another Equipment you control enters`) takes from its `another
/// SUBTYPE` alternatives, as [`presupposed_source_nominal`] does for a card
/// type: `another` names one more member of the same kind, so the
/// contrasted source has the subtype every such alternative guarantees.
/// A source without a contrasted `another` branch presupposes nothing.
/// It is a lexical antecedent only (`attach that Equipment`); the event's
/// object keeps its runtime identity.
pub(in crate::oracle::canonical) fn presupposed_source_subtype(
    alternatives: &[super::PermanentDiedEventBranchNode],
) -> Option<String> {
    if !alternatives
        .iter()
        .any(|branch| matches!(branch, super::PermanentDiedEventBranchNode::Source(_)))
    {
        return None;
    }
    let mut contrasted = alternatives.iter().filter_map(|branch| match branch {
        super::PermanentDiedEventBranchNode::Filtered {
            predicate,
            exclude_source: true,
            ..
        } => Some(guaranteed_subtypes(predicate)),
        _ => None,
    });
    let first = contrasted.next()?;
    let rest = contrasted.collect::<Vec<_>>();
    first.into_iter().find(|subtype| {
        rest.iter().all(|subtypes| {
            subtypes
                .iter()
                .any(|other| other.eq_ignore_ascii_case(subtype))
        })
    })
}

/// Resolves `it` / `he` / `she` or `that NOUN` against the environment.
pub(in crate::oracle::canonical) fn recognize_bound_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    if cursor
        .peek()
        .is_some_and(super::reference::is_source_anaphor)
    {
        let reference =
            resolve_pronoun_antecedent(environment).map_err(|expected| cursor.fail(expected))?;
        let pronoun = cursor.peek().expect("checked object anaphor").to_owned();
        cursor.consume(&pronoun)?;
        return Ok(reference);
    }
    recognize_nominal_object_reference(cursor, environment)
}

/// `that creature` / `that permanent`: a nominal anaphor. Without a lexical
/// antecedent a block event's other combatant is the creature named (every
/// blocker and blocked object is a creature); otherwise the nominal must
/// follow from the selector that declared the antecedent target.
pub(in crate::oracle::canonical) fn recognize_nominal_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    recognize_determined_object_reference(cursor, environment, "that", false)
}

/// `that creature` read for its last known information (`If that creature
/// was a Villain`, CR 608.2h): unlike an operand, it may name an event
/// object that left the battlefield.
pub(in crate::oracle::canonical) fn recognize_nominal_object_read(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    recognize_determined_object_reference(cursor, environment, "that", true)
}

/// `the creature` (a definite description, CR 702.32a style): it names the
/// same antecedent `that creature` would, validated against the same
/// declared selector; it never names a new object.
pub(in crate::oracle::canonical) fn recognize_definite_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    // `the chosen creature`, `the other creature`, `the blocking creature`:
    // a role description names the object its producer recorded.
    if super::definite_role_reference_starts(cursor) {
        return super::recognize_definite_role_reference(cursor, environment);
    }
    recognize_determined_object_reference(cursor, environment, "the", false)
}

/// Whether `the NOUN` names an antecedent of the environment for a read of
/// its last known information (CR 608.2h). When it does and the operand
/// reading above fails, the antecedent exists but cannot be acted on (an
/// event object that left the battlefield, a moved card that is no longer a
/// permanent): that refusal is committed, and no other reading of `the
/// NOUN` (the source's own description) may replace it. Lexical trial only.
pub(in crate::oracle::canonical) fn definite_object_antecedent_exists(
    cursor: &OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> bool {
    let mut trial = cursor.clone();
    if super::definite_role_reference_starts(&trial) {
        return super::recognize_definite_role_reference(&mut trial, environment).is_ok();
    }
    recognize_determined_object_reference(&mut trial, environment, "the", true).is_ok()
}

/// `that spell` names the spell a cast event records (CR 601.2i, 603.2)
/// when the frame binds one and no declared target of the program is a
/// spell the demonstrative could restate instead (`counter target spell
/// with the same name as that spell` stays ambiguous and keeps the
/// ordinary resolver's diagnostic). Lexical lookahead plus the frame slot.
fn event_spell_anaphor_starts(
    cursor: &OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> bool {
    let spell = [TargetNominal::Domain(ObjectKind::Spell)];
    environment.frame.event_spell
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && nominal_disjunction_at(cursor, 1).is_some_and(|(nominals, _)| nominals == spell)
        && !environment
            .declared_target
            .as_ref()
            .is_some_and(|target| stack_selector_names_spell(&target.selector, &spell))
        && !environment
            .object
            .as_ref()
            .is_some_and(|object| antecedent_names(object, &spell))
}

/// `that spell` inside the amount of a spell-population cost modification
/// (`for each card with the same name as that spell in your graveyard`): the
/// spell whose cost is being determined (CR 601.2f). Lexical lookahead over
/// the environment the cost reader installed.
fn costed_spell_anaphor_starts(
    cursor: &OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> bool {
    environment.costed_spell
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && nominal_disjunction_at(cursor, 1)
            .is_some_and(|(nominals, _)| nominals == [TargetNominal::Domain(ObjectKind::Spell)])
}

/// Reads `read` with `that spell` naming the spell whose cost a static cost
/// modification of a spell population is determining (CR 601.2f).
pub(in crate::oracle::canonical) fn with_costed_spell<T>(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.costed_spell = true;
    with_installed_environment(cursor, environment, read)
}

/// The anchor of a relation that compares one characteristic of its anchor
/// (`a card with the same name as that creature`, `with the same mana value
/// as that spell`, CR 201.2, 202.3): a read of the anchor's
/// characteristics, never an operand on it (CR 608.2h). The one antecedent
/// registry resolves the demonstrative as such a read, so an event object
/// that left the battlefield (`Whenever a nontoken creature you control
/// dies, ... the same name as that creature`) is named and read as its last
/// known information, and `that spell` after a cast event names the cast
/// spell (`EventSpell`). `None` when no demonstrative anchor starts at the
/// cursor: the relation's own anchor reader continues (a pronoun, a
/// description, a query). An unresolved demonstrative is the registry's
/// committed diagnostic; nothing is guessed.
pub(in crate::oracle::canonical) fn recognize_characteristic_relation_anchor(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<super::RelationAnchor>> {
    let demonstrative = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"));
    if !demonstrative || !bound_object_reference_starts(cursor) {
        return Ok(None);
    }
    let environment = installed_binding_environment(cursor);
    if event_spell_anaphor_starts(cursor, &environment) {
        cursor.enter("selector.relation.anchor.event-spell");
        cursor.advance_to(cursor.position() + 2)?;
        return Ok(Some(super::RelationAnchor::Described(
            super::DescribedObject::EventSpell,
        )));
    }
    if costed_spell_anaphor_starts(cursor, &environment) {
        cursor.enter("selector.relation.anchor.costed-spell");
        cursor.advance_to(cursor.position() + 2)?;
        return Ok(Some(super::RelationAnchor::Described(
            super::DescribedObject::CostedSpell,
        )));
    }
    let reference = recognize_nominal_object_read(cursor, &environment)?;
    cursor.enter("selector.relation.anchor.characteristic-read");
    cursor.require(
        matches!(
            reference,
            PermanentEffectReference::Target(_) | PermanentEffectReference::TargetSet(_)
        ) || crate::oracle::canonical::effects::bound_permanent_reference_value(reference, &[])
            .is_some(),
        "a bound anchor object the relation can name at resolution",
    )?;
    Ok(Some(super::RelationAnchor::Object(reference)))
}

/// The registered nominals of a disjunctive nominal phrase starting `offset`
/// tokens after the cursor (`creature`, `creature or planeswalker`), with
/// its token width. Lexical lookahead only; it proves no binding.
fn nominal_disjunction_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(Vec<TargetNominal>, usize)> {
    let nominal_at = |index: usize| {
        cursor
            .token_slice(cursor.position() + index, cursor.position() + index + 1)
            .first()
            .filter(|token| token.token_type != "possessiveTypeWord")
            .and_then(|token| registered_nominal(&token.raw))
    };
    let mut nominals = vec![nominal_at(offset)?];
    let mut width = 1;
    // `that creature or planeswalker`: each further nominal follows `or`.
    while cursor
        .peek_ahead(offset + width)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        && let Some(next) = nominal_at(offset + width + 1)
    {
        nominals.push(next);
        width += 2;
    }
    Some((nominals, width))
}

fn recognize_determined_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
    determiner: &str,
    departed_readable: bool,
) -> MachineResult<PermanentEffectReference> {
    cursor.enter("permanent.subject.nominal-anaphor");
    cursor.require(!environment.sibling_target_slot, SIBLING_TARGET_ANCHOR)?;
    cursor.consume(determiner)?;
    cursor.enter("permanent.subject.nominal-anaphor.nominal");
    // `that player`, `that opponent`, `that mana`: the head names an
    // antecedent of another kind than an object (a player, produced mana);
    // the object reader reports the kind it cannot denote instead of a
    // missing nominal (`NominalHeadKind`).
    if let Some(kind) = cursor.peek().and_then(non_object_nominal_head) {
        cursor.enter(kind.state());
        return Err(cursor.fail(kind.expected()));
    }
    let Some((nominals, width)) = nominal_disjunction_at(cursor, 0) else {
        // `that Sliver`, `That Dragon`: a subtype head (CR 205.3) names the
        // antecedent whose selection guarantees that subtype.
        let subtype = (determiner == "that")
            .then(|| subtype_nominal_at(cursor, 0))
            .flatten()
            .ok_or_else(|| cursor.fail("a registered card type or permanent nominal"))?;
        cursor.enter("permanent.subject.nominal-anaphor.antecedent");
        let reference = resolve_subtype_antecedent(environment, &subtype, departed_readable)
            .map_err(|expected| cursor.fail(expected))?;
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(reference);
    };
    cursor.enter("permanent.subject.nominal-anaphor.antecedent");
    let reference = resolve_nominal_antecedent(environment, &nominals, departed_readable)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.advance_to(cursor.position() + width)?;
    Ok(reference)
}

/// The kind of a definite head that names no object (`that player`, `that
/// opponent`, `that mana`): its antecedent belongs to the player or mana
/// registries, which an object reader cannot denote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum NominalHeadKind {
    /// `that player`, `that opponent` (CR 102.1, 102.2).
    Player,
    /// `that mana` (CR 106.1): mana an earlier action produced.
    Mana,
}

impl NominalHeadKind {
    pub(in crate::oracle::canonical) fn state(self) -> &'static str {
        match self {
            Self::Player => "permanent.subject.nominal-anaphor.player-head",
            Self::Mana => "permanent.subject.nominal-anaphor.mana-head",
        }
    }

    pub(in crate::oracle::canonical) fn expected(self) -> &'static str {
        match self {
            Self::Player => {
                "an object nominal; the head names a player antecedent, which an object reader cannot denote"
            }
            Self::Mana => {
                "an object nominal; the head names produced mana, whose spending is not an object antecedent"
            }
        }
    }
}

/// The non-object kind a definite head names, if any (`NominalHeadKind`).
pub(in crate::oracle::canonical) fn non_object_nominal_head(raw: &str) -> Option<NominalHeadKind> {
    if raw.eq_ignore_ascii_case("player") || raw.eq_ignore_ascii_case("opponent") {
        Some(NominalHeadKind::Player)
    } else if raw.eq_ignore_ascii_case("mana") {
        Some(NominalHeadKind::Mana)
    } else {
        None
    }
}

/// A registered nominal names a predicate when the predicate guarantees it,
/// or, for `creature`, when every branch heads with a creature subtype
/// (`a Knight you control`, `another Ally`): a creature type is carried only
/// by creatures and Kindred permanents (CR 205.3m), and the anaphor names the
/// same object either way.
pub(in crate::oracle::canonical) fn predicate_names_nominal(
    predicate: &ObjectPredicate,
    nominal: TargetNominal,
) -> bool {
    selector_implies_nominal(
        &TargetSelector::Object(predicate.clone()),
        &nominal.as_predicate(),
    ) || (nominal == TargetNominal::CardType(ObjectCardType::Creature)
        && predicate.has_creature_subtype_head()
        && predicate.supports_domain(ObjectKind::Permanent))
}

/// The nominal `another NOUN` presupposes of the object it is contrasted
/// with (`Ardoz or another creature you control`, `Kemba or another Cat
/// you control`): `another` names one more member of the same kind, so the
/// contrasted source is of the kind the predicate guarantees. The first
/// permanent card type the predicate names wins (a creature subtype head
/// names `creature`), else `permanent`; a predicate naming none of them
/// presupposes nothing. It is a lexical antecedent only: the event's object
/// keeps its runtime identity, and a nominal anaphor still follows from it.
pub(in crate::oracle::canonical) fn nominal_presupposed_by_another(
    predicate: &ObjectPredicate,
) -> Option<TargetNominal> {
    const KINDS: [ObjectCardType; 6] = [
        ObjectCardType::Creature,
        ObjectCardType::Artifact,
        ObjectCardType::Enchantment,
        ObjectCardType::Land,
        ObjectCardType::Planeswalker,
        ObjectCardType::Battle,
    ];
    KINDS
        .into_iter()
        .map(TargetNominal::CardType)
        .chain(std::iter::once(TargetNominal::Domain(
            ObjectKind::Permanent,
        )))
        .find(|nominal| predicate_names_nominal(predicate, *nominal))
}

/// The nominal a source branch written by name (`Ardoz or another creature
/// you control enters`) takes from its `another NOUN` alternatives: every
/// such alternative must presuppose the same nominal. A source surface
/// without a contrasted `another` branch (`Ardoz or a Cat`) presupposes
/// nothing, and the source branch keeps no nominal.
pub(in crate::oracle::canonical) fn presupposed_source_nominal(
    alternatives: &[super::PermanentDiedEventBranchNode],
) -> Option<TargetNominal> {
    if !alternatives
        .iter()
        .any(|branch| matches!(branch, super::PermanentDiedEventBranchNode::Source(_)))
    {
        return None;
    }
    let mut presupposed = alternatives.iter().filter_map(|branch| match branch {
        super::PermanentDiedEventBranchNode::Filtered {
            predicate,
            exclude_source: true,
            ..
        } => Some(nominal_presupposed_by_another(predicate)),
        _ => None,
    });
    let first = presupposed.next()??;
    presupposed
        .all(|nominal| nominal == Some(first))
        .then_some(first)
}

/// A disjunctive nominal (`creature or planeswalker`) names a predicate when
/// one of its nominals does, or when every branch of a disjunctive predicate
/// is named by one of them (`target creature or planeswalker`, `Kemba or
/// another Cat you control`: each branch is a creature).
fn predicate_names_nominals(predicate: &ObjectPredicate, nominals: &[TargetNominal]) -> bool {
    nominals
        .iter()
        .any(|nominal| predicate_names_nominal(predicate, *nominal))
        || (!nominals.is_empty()
            && matches!(
                predicate,
                ObjectPredicate::Union(branches)
                    if !branches.is_empty()
                        && branches
                            .iter()
                            .all(|branch| predicate_names_nominals(branch, nominals))
            ))
}

/// The selector form of [`predicate_names_nominals`]: each branch of a
/// selector union must be named.
pub(in crate::oracle::canonical) fn selector_names_nominals(
    selector: &TargetSelector,
    nominals: &[TargetNominal],
) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate_names_nominals(predicate, nominals)
        }
        TargetSelector::Union(branches) => {
            !branches.is_empty()
                && branches
                    .iter()
                    .all(|branch| selector_names_nominals(branch, nominals))
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
    }
}

/// The permanent a move put onto the battlefield is named by `permanent`
/// whatever card it was (CR 110.1), and by any nominal its retyped
/// selector names (`creature` after `return target creature card ... to the
/// battlefield`, CR 400.7).
fn moved_permanent_names(antecedent: &ObjectSubjectAntecedent, nominals: &[TargetNominal]) -> bool {
    nominals
        .iter()
        .any(|nominal| *nominal == TargetNominal::Domain(ObjectKind::Permanent))
        || antecedent_names(antecedent, nominals)
}

fn antecedent_names(antecedent: &ObjectSubjectAntecedent, nominals: &[TargetNominal]) -> bool {
    antecedent
        .selector
        .as_ref()
        .is_some_and(|selector| selector_names_nominals(selector, nominals))
}

/// A reference that denotes one object. A declared set and the tokens of a
/// creation action are object sets, never a singular antecedent.
pub(in crate::oracle::canonical) fn singular_reference(
    reference: PermanentEffectReference,
) -> bool {
    !matches!(
        reference,
        PermanentEffectReference::TargetSet(_)
            | PermanentEffectReference::Observed(TypedObservedEventObject::CreatedTokens)
    ) && reference != event_object_set_reference()
}

const PLURAL_SET_FOR_SINGULAR: &str =
    "a singular antecedent; the preceding action declared or produced several objects";

/// The environment a singular nominal anaphor (`that card`, `that
/// creature`) resolves in: the resolving spell a preposed cast fact names
/// answers only a bare pronoun (`it deals`), never a noun the program's
/// earlier object carries (`If this spell was kicked, instead put that card
/// onto the battlefield`, CR 608.2c).
pub(in crate::oracle::canonical) fn nominal_anaphor_environment(
    environment: &BindingEnvironment,
) -> BindingEnvironment {
    let mut nominal = environment.clone();
    if matches!(
        nominal.object_producer,
        Some(ObjectProducer::CastFactSpell(_))
    ) {
        nominal.object_producer = None;
    }
    nominal
}

/// The diagnostic of a singular object pronoun without an antecedent.
pub(in crate::oracle::canonical) const PRONOUN_ANTECEDENT_MISSING: &str =
    "a source binding or preceding singular permanent subject in this lexical scope";

/// The one resolver of a singular object pronoun (`it`, `he`, `she`): the
/// proven lexical antecedent of the position being read
/// (`resolve_lexical_pronoun_antecedent`), else the declared target that
/// dealt the latest action's damage as that action's only declared
/// permanent (`Target creature you control deals damage equal to its power
/// to any other target. Then sacrifice it.`, CR 608.2c). A refused lexical
/// antecedent (a plural set, a departed result, a sibling target slot)
/// keeps its own diagnostic; only a missing one reads the damage source.
pub(in crate::oracle::canonical) fn resolve_pronoun_antecedent(
    environment: &BindingEnvironment,
) -> Result<PermanentEffectReference, &'static str> {
    match resolve_lexical_pronoun_antecedent(environment) {
        Err(PRONOUN_ANTECEDENT_MISSING) => environment
            .declared_damage_source
            .map(PermanentEffectReference::Target)
            .ok_or(PRONOUN_ANTECEDENT_MISSING),
        resolved => resolved,
    }
}

/// The lexical part of `resolve_pronoun_antecedent`: every antecedent the
/// program's scope proves, without the latest damage action's declared
/// source. The damage-source reader consults it, since it reads that source
/// itself (`BindingEnvironment::damage_source`). A preceding plural set is
/// a number mismatch, not an antecedent.
pub(in crate::oracle::canonical) fn resolve_lexical_pronoun_antecedent(
    environment: &BindingEnvironment,
) -> Result<PermanentEffectReference, &'static str> {
    if environment.sibling_target_slot {
        return Err(SIBLING_TARGET_ANCHOR);
    }
    // The resolving spell a preposed cast fact just named is the nearest
    // antecedent of a bare pronoun (`If this spell was kicked, it deals`).
    if let Some(ObjectProducer::CastFactSpell(source)) = environment.object_producer {
        return Ok(PermanentEffectReference::Source(source));
    }
    if let Some(object) = environment.object.as_ref() {
        return Ok(object.reference);
    }
    // The one object an earlier action selected or moved: an operand reader
    // acts on a permanent, so a result that is no longer one is refused
    // with its own diagnostic (CR 400.7).
    if let Some(result) = environment
        .result_object
        .as_ref()
        .filter(|result| result.number == GrammaticalNumber::Singular)
    {
        return if result.reference.permanent {
            Ok(result.permanent_reference())
        } else {
            Err(DEPARTED_ACTION_RESULT_OPERAND)
        };
    }
    if environment
        .objects
        .as_ref()
        .is_some_and(|set| set.number == GrammaticalNumber::Plural)
    {
        return Err(PLURAL_SET_FOR_SINGULAR);
    }
    // `you may tap target creature you control. If you do, it deals ...`:
    // the one permanent the outcome's producing instruction declared.
    if let Some(reference) = prior_step_target_reference(environment, &[]) {
        return Ok(reference);
    }
    Err(PRONOUN_ANTECEDENT_MISSING)
}

/// The diagnostic of a copied card without a producer in the program.
pub(in crate::oracle::canonical) const COPIED_CARD_MISSING: &str = "a card this program declared as its one target or moved or selected on resolution, as the copied object (CR 707.2)";

/// The diagnostic of a copied card two antecedents of the same action name.
pub(in crate::oracle::canonical) const COPIED_CARD_AMBIGUOUS: &str = "exactly one antecedent for the copied card; a declared card target and the card the same action moved both match";

/// The diagnostic of `the exiled card` without an exile of this program: the
/// card a linked ability exiled (CR 607.2a) has no copy reference yet.
pub(in crate::oracle::canonical) const COPIED_LINKED_EXILE: &str = "an exile of this program for `the exiled card`; a card a linked ability exiled (CR 607.2a) is not a copied object here";

/// The diagnostic of a copy of a permanent that left the battlefield whose
/// copiable values as it last existed are not recorded (CR 400.7, 608.2h).
pub(in crate::oracle::canonical) const COPIED_DEPARTED_UNRECORDED: &str = "an object whose copiable values as it last existed are recorded (CR 608.2h, 707.2); only the triggering event's object and cards keep them";

/// The one resolver of a copied card (CR 707.2): a copy reads only the
/// copiable values of its object, in whatever zone it is, so a card the
/// program declared or moved is a legal antecedent although it is no
/// permanent. The nearest of the program's singular card target and of the
/// one card an earlier action moved or selected wins (CR 608.2c); `verb`
/// restricts the result to its producing verb (`the exiled card`). A
/// sacrificed permanent is not the card it became (CR 400.7) and keeps no
/// copiable values as it last existed. Missing and ambiguous antecedents
/// keep distinct diagnostics.
pub(in crate::oracle::canonical) fn resolve_copied_card_antecedent(
    environment: &BindingEnvironment,
    verb: Option<super::ActionResultVerb>,
) -> Result<PermanentEffectReference, &'static str> {
    let target = environment
        .card_target
        .as_ref()
        .filter(|_| verb.is_none())
        .map(|target| target.binding);
    let result = environment.result_object.as_ref().filter(|result| {
        result.number == GrammaticalNumber::Singular
            && !result.reference.permanent
            && verb.is_none_or(|verb| result.verb == Some(verb))
    });
    match (target, result) {
        (Some(target), Some(result)) if target.effect_index == result.reference.effect_index => {
            Err(COPIED_CARD_AMBIGUOUS)
        }
        (Some(target), Some(result)) if target.effect_index > result.reference.effect_index => {
            Ok(PermanentEffectReference::Target(target))
        }
        (_, Some(result)) => {
            if result.verb == Some(super::ActionResultVerb::Sacrificed) {
                return Err(COPIED_DEPARTED_UNRECORDED);
            }
            Ok(result.permanent_reference())
        }
        (Some(target), None) => Ok(PermanentEffectReference::Target(target)),
        (None, None) => match prior_step_copied_card(environment, verb) {
            Some(reference) => Ok(reference),
            None if verb == Some(super::ActionResultVerb::Exiled) => Err(COPIED_LINKED_EXILE),
            None => Err(COPIED_CARD_MISSING),
        },
    }
}

/// The copied card of an outcome body (`you may exile target creature card
/// from your graveyard. If you do, create a token that's a copy of that
/// card`, CR 603.12, 707.2): the one card the producing instruction or the
/// paid resolution cost moved, restricted to `verb` when the participle
/// names one. A sacrificed permanent is not the card it became (CR 400.7).
fn prior_step_copied_card(
    environment: &BindingEnvironment,
    verb: Option<super::ActionResultVerb>,
) -> Option<PermanentEffectReference> {
    environment
        .frame
        .prior_step_result
        .as_ref()
        .filter(|prior| {
            prior.number == GrammaticalNumber::Singular
                && !prior.reference.permanent
                && prior.verb != Some(super::ActionResultVerb::Sacrificed)
                && verb.is_none_or(|verb| prior.verb == Some(verb))
        })
        .map(ActionResultObject::permanent_reference)
}

/// The object a copy names with a pronoun (`a copy of it`): the proven
/// pronoun antecedent, else, when that antecedent is a card an earlier
/// action moved or no permanent antecedent exists, the copied card the
/// program declared or moved (`resolve_copied_card_antecedent`).
pub(in crate::oracle::canonical) fn resolve_copied_pronoun_antecedent(
    environment: &BindingEnvironment,
) -> Result<PermanentEffectReference, &'static str> {
    match resolve_pronoun_antecedent(environment) {
        Ok(reference) => Ok(reference),
        Err(expected) if expected == DEPARTED_ACTION_RESULT_OPERAND => {
            resolve_copied_card_antecedent(environment, None)
        }
        Err(expected) => resolve_copied_card_antecedent(environment, None).map_err(|_| expected),
    }
}

/// Whether a copy may read `reference` (CR 707.2): every object it names
/// for its copiable values, except an event object that left the
/// battlefield whose departure the runtime does not capture for this
/// reference kind, and a sacrificed permanent read as an action result.
pub(in crate::oracle::canonical) fn copied_reference_admitted(
    environment: &BindingEnvironment,
    reference: PermanentEffectReference,
) -> Result<(), &'static str> {
    if environment
        .frame
        .event_object
        .as_ref()
        .is_some_and(|slot| slot.departed && slot.reference == reference)
        && reference != PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent)
    {
        return Err(COPIED_DEPARTED_UNRECORDED);
    }
    if let PermanentEffectReference::ActionResult(produced) = reference
        && !produced.permanent
        && environment.result_object.as_ref().is_some_and(|result| {
            result.reference == produced && result.verb == Some(super::ActionResultVerb::Sacrificed)
        })
    {
        return Err(COPIED_DEPARTED_UNRECORDED);
    }
    Ok(())
}

/// The one resolver of a singular nominal anaphor (`that creature`, `the
/// permanent`, `that creature or planeswalker`, CR 608.2c). In order: a
/// block event's other combatant; a lexical target whose declared selector
/// names the nominal; the event's object when the event wrote that nominal
/// for it; the program's singular antecedent (a declared target, the card a
/// move put onto the battlefield, an equipped creature); the one token the
/// preceding action created. `departed_readable` admits an event object that
/// left the battlefield, for a read of its last known information only
/// (CR 400.7, 608.2h). Anything else is a committed diagnostic.
pub(in crate::oracle::canonical) fn resolve_nominal_antecedent(
    environment: &BindingEnvironment,
    nominals: &[TargetNominal],
    departed_readable: bool,
) -> Result<PermanentEffectReference, &'static str> {
    let creature = TargetNominal::CardType(ObjectCardType::Creature);
    // A declared target whose environment slot lost its selector (an
    // outcome or replacing sentence restating the program's target) takes
    // the selector the program declared it with.
    let restated;
    let environment = match with_declared_object_selector(environment) {
        Some(filled) => {
            restated = filled;
            &restated
        }
        None => environment,
    };
    // `For each creature you control, ... that creature`: the loop variable
    // of the enclosing collection iteration is the nearest antecedent with a
    // nominal its query guarantees (a battlefield permanent: `permanent`
    // names it whatever the query is), before the program's results and the
    // event's object (CR 608.2c).
    if let Some(member) = environment.object.as_ref().filter(|member| {
        super::iteration_member_of(member.reference).is_some()
            && (antecedent_names(member, nominals)
                || nominals.contains(&TargetNominal::Domain(ObjectKind::Permanent)))
    }) {
        return Ok(member.reference);
    }
    // `that card` names a card, which is no permanent operand: the card a
    // program action moved or selected, or the card it declared, read for
    // its characteristics in its zone (CR 400.7, 608.2h).
    if nominals == [TargetNominal::Domain(ObjectKind::Card)]
        && let Some(card) = restated_card_antecedent(environment)
    {
        return Ok(card);
    }
    if environment.frame.combat_counterpart
        && !environment.local_object_scope
        && nominals == [creature]
    {
        return Ok(PermanentEffectReference::Observed(
            TypedObservedEventObject::CombatCounterpart,
        ));
    }
    // The object a later action of the program selected or moved is the
    // nearest antecedent with this nominal (CR 608.2c), unless a target an
    // even later action declared has it: `Target player sacrifices a
    // creature of their choice. You gain life equal to that creature's
    // toughness.` A result that is no longer a permanent answers only a
    // read of its last known information (CR 400.7, 608.2h).
    if let Some(result) = environment
        .result_object
        .as_ref()
        .filter(|result| result.names(nominals))
        && !environment.object.as_ref().is_some_and(|antecedent| {
            matches!(
                antecedent.reference,
                PermanentEffectReference::Target(binding)
                    if binding.effect_index > result.reference.effect_index
            ) && antecedent_names(antecedent, nominals)
        })
    {
        return if result.reference.permanent || departed_readable {
            Ok(result.permanent_reference())
        } else {
            Err(DEPARTED_ACTION_RESULT_OPERAND)
        };
    }
    // A lexical target with this nominal wins, and so does the permanent a
    // move of this program put onto the battlefield (the event's dying
    // object a move returned is that new permanent, CR 400.7); otherwise
    // the event's object when the event wrote this nominal for it.
    let lexical = environment
        .object
        .as_ref()
        .filter(|antecedent| match antecedent.reference {
            PermanentEffectReference::Target(_) => antecedent_names(antecedent, nominals),
            PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield) => {
                moved_permanent_names(antecedent, nominals)
            }
            _ => false,
        });
    if lexical.is_none()
        && let Some(slot) = environment
            .frame
            .event_object
            .as_ref()
            .filter(|slot| slot.names(nominals))
    {
        // An operand reader acts on the permanent (tap, destroy, deal damage
        // to). A departed event object (`a creature dies`) is a new object in
        // another zone (CR 400.7); only a read of its last known information
        // (a condition, a property, its controller) may name it.
        if slot.departed && !departed_readable {
            return Err(
                "a permanent for the nominal anaphor; the event's object left the battlefield",
            );
        }
        return Ok(slot.reference);
    }
    if let Some(antecedent) = environment.object.as_ref() {
        match antecedent.reference {
            // The permanent a move put onto the battlefield is a permanent
            // whatever card it was (CR 110.1, 400.7): `that permanent`
            // names it; any other nominal follows from its card's selector.
            PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield)
                if moved_permanent_names(antecedent, nominals) =>
            {
                return Ok(antecedent.reference);
            }
            // A declared target, or the card a move put onto the battlefield
            // (its declared card predicate is the selector the nominal must
            // follow from).
            PermanentEffectReference::Target(_)
            | PermanentEffectReference::Observed(TypedObservedEventObject::MovedOntoBattlefield) => {
                let selector = antecedent
                    .selector
                    .as_ref()
                    .ok_or("the declared selector of the preceding permanent target")?;
                // `Counter target spell. If that spell ...`: a read of the
                // declared stack object, never an operand on it.
                if selector_names_nominals(selector, nominals)
                    || (departed_readable && stack_selector_names_spell(selector, nominals))
                {
                    return Ok(antecedent.reference);
                }
                // `Tap target creature. Untap target artifact. That creature
                // ...`: the nearest target lacks the nominal; the one
                // earlier declared target that has it is the antecedent.
                return match declared_object_antecedent(environment, nominals)? {
                    Some(declared) => Ok(PermanentEffectReference::Target(declared.binding)),
                    None => Err("a nominal implied by the preceding target's declared selector"),
                };
            }
            // An Equipment equips only a creature (CR 301.5).
            PermanentEffectReference::Attached(AttachedObjectRole::Equipped)
                if nominals == [creature] =>
            {
                return Ok(antecedent.reference);
            }
            // `Whenever this creature blocks a creature, tap that creature.
            // That creature doesn't untap ...`: an earlier action of the
            // program already named the block record's other combatant, which
            // stays the lexical antecedent; every blocker and blocked object
            // is a creature (CR 509.1a, 509.1h). The runtime denotes it only
            // while it is the incarnation the record saw (CR 400.7), so only
            // an operand names it here: no last known information of the
            // counterpart is recorded for a read after it left.
            PermanentEffectReference::Observed(TypedObservedEventObject::CombatCounterpart)
                if nominals == [creature] && !departed_readable =>
            {
                return Ok(antecedent.reference);
            }
            // `enchanted creature ... that creature`: the one permanent the
            // Aura enchants, whose kind its enchant ability fixes (CR
            // 303.4a); the anaphor names that object by a permanent nominal.
            // When the event wrote the enchanted object with its own noun
            // (`Whenever enchanted land becomes tapped`), that noun is what
            // is known of it: `that creature` must follow from it.
            PermanentEffectReference::Attached(AttachedObjectRole::Enchanted)
                if names_one_permanent_kind(nominals)
                    && environment.frame.event_object.as_ref().is_none_or(|slot| {
                        slot.reference != antecedent.reference || slot.names(nominals)
                    }) =>
            {
                return Ok(antecedent.reference);
            }
            // An antecedent a producer registered with its selector
            // (`with_registered_antecedent`): named when that selector
            // names the nominal, as a declared target is.
            reference
                if singular_reference(reference)
                    && antecedent
                        .selector
                        .as_ref()
                        .is_some_and(|selector| selector_names_nominals(selector, nominals)) =>
            {
                return Ok(reference);
            }
            _ => {}
        }
    }
    // `Counter target spell if that spell ...`: a read of the declared
    // target that need not be a permanent, when its selector names the
    // nominal (a spell on the stack); never an operand.
    if departed_readable
        && let Some(target) = environment.declared_target.as_ref().filter(|target| {
            stack_selector_names_spell(&target.selector, nominals)
                || selector_names_nominals(&target.selector, nominals)
        })
        && environment.object.is_none()
    {
        return Ok(PermanentEffectReference::Target(target.binding));
    }
    // `Choose target creature. Reveal cards ... That creature gets ...`:
    // the one singular permanent target the program declared with this
    // nominal. Targets are declared for the whole ability (CR 601.2c), so a
    // later action that introduced no object of this nominal leaves it the
    // antecedent; two declared targets with the nominal are ambiguous.
    let declared = declared_object_antecedent(environment, nominals);
    // `Create a 1/1 Otter creature token. ... that creature`: the one token
    // the preceding action created, with the types it was created with.
    if let Some(set) = environment.objects.as_ref() {
        match (set.number, set.denotes.bound()) {
            (GrammaticalNumber::Singular, Some(reference))
                if set
                    .selector
                    .as_ref()
                    .is_some_and(|selector| selector_names_nominals(selector, nominals)) =>
            {
                return Ok(reference);
            }
            (GrammaticalNumber::Plural, _)
                if environment.object.is_none() && !matches!(declared, Ok(Some(_))) =>
            {
                return Err(PLURAL_SET_FOR_SINGULAR);
            }
            _ => {}
        }
    }
    if let Some(declared) = declared? {
        return Ok(PermanentEffectReference::Target(declared.binding));
    }
    // `you may discard a nonland card. If you do, search your library for a
    // card with the same mana value as that card`: the one object the
    // outcome's producing instruction selected or moved, when the body has
    // no nearer antecedent with this nominal (CR 603.12, 608.2c).
    if let Some(prior) = environment
        .frame
        .prior_step_result
        .as_ref()
        .filter(|prior| prior.names(nominals))
        && environment.result_object.is_none()
        && environment.object.is_none()
    {
        return if prior.reference.permanent || departed_readable {
            Ok(prior.permanent_reference())
        } else {
            Err(DEPARTED_ACTION_RESULT_OPERAND)
        };
    }
    // `you may put three +1/+1 counters on target land you control. If you
    // do, that land becomes ...`: the one permanent the outcome's producing
    // instruction declared, when its selector names the nominal.
    if let Some(reference) = prior_step_target_reference(environment, nominals) {
        return Ok(reference);
    }
    // `Whenever you cast a creature spell, that creature enters with ...`:
    // the permanent the cast spell becomes (CR 608.3f) is a new object
    // (CR 400.7); no cast record is carried onto it, so the read is
    // refused with its own diagnostic rather than as a missing antecedent.
    if environment.frame.event_spell
        && environment.object.is_none()
        && names_one_permanent_kind(nominals)
    {
        return Err(CAST_SPELL_PERMANENT_UNCARRIED);
    }
    // `If it's a creature card, put it onto the battlefield. That creature
    // gains haste ...`: the permanent a closed conditional branch put onto
    // the battlefield, named by a nominal its branch condition proves.
    if let Some(moved) = environment
        .branch_moved_object
        .as_ref()
        .filter(|moved| moved_permanent_names(moved, nominals))
    {
        return Ok(moved.reference);
    }
    // `you may pay {1}{G} if this permanent is attached to a creature you
    // control. If you do, create a token that's a copy of that creature`:
    // the permanent the producer's condition proved the source attached to,
    // named by a nominal its anchor query guarantees (CR 301.5a, 303.4a). It
    // is the farthest antecedent: every nearer object of the body wins.
    if environment
        .frame
        .attachment_host
        .as_ref()
        .is_some_and(|selector| selector_names_nominals(selector, nominals))
    {
        return Ok(PermanentEffectReference::Attached(
            environment
                .source_attachment
                .unwrap_or(AttachedObjectRole::Enchanted),
        ));
    }
    Err(match environment.object {
        None => "a preceding singular permanent subject in this lexical scope",
        Some(_) => "a declared target as the nominal anaphor antecedent",
    })
}

/// The diagnostic of a nominal anaphor two singular permanent targets of the
/// program name (`Choose target artifact and target artifact. ... that
/// artifact`): no nearer antecedent decides between them (CR 608.2c).
pub(in crate::oracle::canonical) const DECLARED_ANTECEDENT_AMBIGUOUS: &str = "exactly one declared target for the nominal anaphor; several singular targets this program declared have this nominal";

/// The one singular permanent target the program declared whose selector
/// names `nominals` (`declared_objects`, CR 115.1, 601.2c): `Ok(None)` when
/// none has the nominal, the ambiguity diagnostic when several do. The
/// declaration order never decides between two such targets.
pub(in crate::oracle::canonical) fn declared_object_antecedent<'a>(
    environment: &'a BindingEnvironment,
    nominals: &[TargetNominal],
) -> Result<Option<&'a DeclaredTargetAntecedent>, &'static str> {
    let mut matching = environment
        .declared_objects
        .iter()
        .filter(|declared| selector_names_nominals(&declared.selector, nominals));
    let Some(first) = matching.next() else {
        return Ok(None);
    };
    if matching.next().is_some() {
        return Err(DECLARED_ANTECEDENT_AMBIGUOUS);
    }
    Ok(Some(first))
}

/// The environment with the declared selector of its singular target
/// antecedent restored from the program's declarations, when the slot that
/// published the antecedent carried none (`Some` only then). The binding
/// identifies the declaration; nothing else is borrowed.
fn with_declared_object_selector(environment: &BindingEnvironment) -> Option<BindingEnvironment> {
    let object = environment.object.as_ref()?;
    let PermanentEffectReference::Target(binding) = object.reference else {
        return None;
    };
    if object.selector.is_some() {
        return None;
    }
    let declared = environment
        .declared_objects
        .iter()
        .find(|declared| declared.binding == binding)?;
    let mut filled = environment.clone();
    if let Some(object) = filled.object.as_mut() {
        object.selector = Some(declared.selector.clone());
    }
    Some(filled)
}

/// The card `that card` restates (CR 608.2c): the nearest of the one card
/// an earlier action of the program moved or selected and of the card
/// target a zone change of the program declared and moved, else the one
/// card the producing instruction of an outcome moved or selected. A card
/// is read where it is, for its characteristics (CR 400.7); a sacrificed
/// permanent is not the card it became. `None` when no card is in scope,
/// so the ordinary antecedents keep their diagnostics.
fn restated_card_antecedent(environment: &BindingEnvironment) -> Option<PermanentEffectReference> {
    let card_result = |result: &ActionResultObject| {
        result.number == GrammaticalNumber::Singular
            && !result.reference.permanent
            && result.verb != Some(super::ActionResultVerb::Sacrificed)
    };
    let result = environment
        .result_object
        .as_ref()
        .filter(|result| card_result(result));
    let target = moved_card_target_reference(environment, TargetNominal::Domain(ObjectKind::Card));
    let nearest = match (result, target) {
        (Some(result), Some(PermanentEffectReference::ActionResult(target)))
            if target.effect_index > result.reference.effect_index =>
        {
            Some(PermanentEffectReference::ActionResult(target))
        }
        (Some(result), _) => Some(result.permanent_reference()),
        (None, target) => target,
    };
    if nearest.is_some() {
        return nearest;
    }
    environment
        .frame
        .prior_step_result
        .as_ref()
        .filter(|prior| card_result(prior))
        .map(ActionResultObject::permanent_reference)
}

/// The diagnostic of a nominal anaphor naming the permanent a cast spell
/// becomes (CR 608.3f, 400.7).
pub(in crate::oracle::canonical) const CAST_SPELL_PERMANENT_UNCARRIED: &str = "an object of this ability for the nominal; the permanent the cast spell becomes is a new object (CR 400.7, 608.3f) and the cast record is not carried onto it";

/// `spell` names a declared stack-object target whose selector guarantees
/// a spell (CR 112.1, 115.1); an ability on the stack is no spell.
fn stack_selector_names_spell(selector: &TargetSelector, nominals: &[TargetNominal]) -> bool {
    fn guarantees_spell(predicate: &super::StackItemPredicate) -> bool {
        match predicate {
            super::StackItemPredicate::Spell => true,
            super::StackItemPredicate::Intersection(operands) => {
                operands.iter().any(guarantees_spell)
            }
            super::StackItemPredicate::Union(operands) => {
                !operands.is_empty() && operands.iter().all(guarantees_spell)
            }
            super::StackItemPredicate::Ability(_)
            | super::StackItemPredicate::Colorless
            | super::StackItemPredicate::Targets(_)
            | super::StackItemPredicate::Controller(_)
            | super::StackItemPredicate::Source(_) => false,
        }
    }
    nominals == [TargetNominal::Domain(ObjectKind::Spell)]
        && matches!(selector, TargetSelector::StackItem(predicate) if guarantees_spell(predicate))
}

/// One nominal that names a kind of battlefield permanent (`creature`,
/// `land`, `permanent`).
fn names_one_permanent_kind(nominals: &[TargetNominal]) -> bool {
    match nominals {
        [TargetNominal::CardType(card_type)] => card_type.is_permanent_type(),
        [TargetNominal::Domain(kind)] => *kind == ObjectKind::Permanent,
        _ => false,
    }
}

/// The one resolver of a possessive `its` in a numeric or condition read
/// (`its power`, `its mana value`): the subject of the clause being read
/// (`it deals damage equal to its power`), else the program's singular
/// antecedent, else the event's grammatical subject, whose last known
/// information still answers the read (CR 608.2h). A set of objects is a
/// number mismatch; nothing is guessed.
pub(in crate::oracle::canonical) fn resolve_possessive_antecedent(
    environment: &BindingEnvironment,
) -> Result<PermanentEffectReference, &'static str> {
    if let Some(subject) = environment.subject {
        return singular_reference(subject)
            .then_some(subject)
            .ok_or(PLURAL_SET_FOR_SINGULAR);
    }
    if let Some(object) = environment.object.as_ref() {
        return singular_reference(object.reference)
            .then_some(object.reference)
            .ok_or(PLURAL_SET_FOR_SINGULAR);
    }
    // The object an earlier action selected or moved is nearer than the
    // event's subject (`When this creature dies, exile the top card of your
    // library. Target opponent loses life equal to its mana value.`); its
    // last known information answers the read (CR 608.2h).
    if let Some(result) = environment
        .result_object
        .as_ref()
        .filter(|result| result.number == GrammaticalNumber::Singular)
    {
        return Ok(result.permanent_reference());
    }
    if let Some(slot) = environment
        .frame
        .event_object
        .as_ref()
        .filter(|slot| slot.subject && relation_supported(slot.reference))
    {
        return Ok(slot.reference);
    }
    if environment
        .objects
        .as_ref()
        .is_some_and(|set| set.number == GrammaticalNumber::Plural)
    {
        return Err(PLURAL_SET_FOR_SINGULAR);
    }
    Err("an event subject or a preceding target that `its` names")
}

/// The object a condition reads (`If it's a creature`, `if its mana value is
/// 2 or less`, `If that creature was a Villain`): the possessive antecedent
/// for a pronoun (empty `nominals`), else the nominal antecedent read for its
/// last known information (CR 608.2h). The sentence-condition grammar calls
/// this resolver instead of guessing a target or an event object.
pub(in crate::oracle::canonical) fn resolve_condition_antecedent(
    environment: &BindingEnvironment,
    nominals: &[TargetNominal],
) -> Result<PermanentEffectReference, &'static str> {
    if nominals.is_empty() {
        resolve_possessive_antecedent(environment)
    } else {
        resolve_nominal_antecedent(environment, nominals, true)
    }
}

/// What a condition pronoun (`it`, `its`, `that card`) names when the
/// program has no permanent subject and no card result in scope: the
/// nearest of a declared target that need not be a permanent and of the one
/// object an earlier action selected or moved, else the spell a cast record
/// binds (CR 601.2c, 603.2, 608.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionPronounAntecedent {
    /// A declared spell, `any target` or other non-permanent target slot.
    Target(super::TargetBinding),
    /// The one object an earlier action of the program selected or moved.
    ActionResult(super::ActionResultReference),
    /// The object the triggering event records as its subject, read for
    /// its last known information once it left the battlefield (CR
    /// 603.10a, 608.2h): `draw a card if its power is 3 or greater` after
    /// the entering creature's draw.
    EventObject(PermanentEffectReference),
    /// The spell the triggering cast record binds.
    EventSpell,
}

/// The diagnostic of a condition over a permanent an earlier action
/// sacrificed: the card it became is another object (CR 400.7) whose
/// characteristics are not its last known information (CR 608.2h).
pub(in crate::oracle::canonical) const SACRIFICED_RESULT_CONDITION: &str = "a condition over an object whose last known information is recorded; the sacrificed permanent is not the card it became (CR 400.7, 608.2h)";

/// The one resolver of a condition pronoun outside the permanent scope
/// (`Counter target spell if its mana value is 2 or less`, `defending
/// player reveals the top card of their library. If it's a land card`,
/// `Whenever you cast a spell, if its mana value is ...`). The latest
/// lexical antecedent wins (CR 608.2c); the cast record is the frame's.
pub(in crate::oracle::canonical) fn resolve_condition_pronoun(
    environment: &BindingEnvironment,
) -> Result<ConditionPronounAntecedent, &'static str> {
    let target = environment
        .declared_target
        .as_ref()
        .map(|target| target.binding);
    let result = environment
        .result_object
        .as_ref()
        .filter(|result| result.number == GrammaticalNumber::Singular);
    match (target, result) {
        (Some(target), Some(result)) if target.effect_index == result.reference.effect_index => {
            Err(
                "exactly one proven antecedent for the pronoun, not a target and a result of the same action",
            )
        }
        (Some(target), Some(result)) if target.effect_index > result.reference.effect_index => {
            Ok(ConditionPronounAntecedent::Target(target))
        }
        (_, Some(result)) => condition_result_antecedent(result),
        (Some(target), None) => Ok(ConditionPronounAntecedent::Target(target)),
        (None, None) => {
            // No lexical antecedent: the event's grammatical subject, then
            // the spell a cast record binds (the frame's antecedents).
            if let Some(slot) = environment
                .frame
                .event_object
                .as_ref()
                .filter(|slot| slot.subject && relation_supported(slot.reference))
            {
                return Ok(ConditionPronounAntecedent::EventObject(slot.reference));
            }
            if environment.frame.event_spell {
                return Ok(ConditionPronounAntecedent::EventSpell);
            }
            Err("one proven singular antecedent for the pronoun")
        }
    }
}

/// `that card` in a condition outside the card-collection scope: the one
/// card an earlier action selected or moved (`Target opponent exiles the
/// top card of their library. If that card is a land card`).
pub(in crate::oracle::canonical) fn resolve_condition_card(
    environment: &BindingEnvironment,
) -> Result<ConditionPronounAntecedent, &'static str> {
    let result = environment
        .result_object
        .as_ref()
        .filter(|result| {
            result.number == GrammaticalNumber::Singular && !result.reference.permanent
        })
        .ok_or("one proven singular card antecedent for `that card`")?;
    condition_result_antecedent(result)
}

fn condition_result_antecedent(
    result: &ActionResultObject,
) -> Result<ConditionPronounAntecedent, &'static str> {
    if !result.reference.permanent && result.verb == Some(super::ActionResultVerb::Sacrificed) {
        return Err(SACRIFICED_RESULT_CONDITION);
    }
    Ok(ConditionPronounAntecedent::ActionResult(result.reference))
}

/// `that NOUN` as the subject of a condition: the nominal antecedent read
/// for its last known information (CR 608.2h), else, for `that spell`, the
/// spell a cast record binds when no lexical spell antecedent has that
/// nominal. Nothing else is guessed.
pub(in crate::oracle::canonical) fn recognize_condition_nominal_object(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<ConditionPronounAntecedentOrObject> {
    let start = cursor.clone();
    match recognize_nominal_object_read(cursor, environment) {
        Ok(reference) => Ok(ConditionPronounAntecedentOrObject::Object(reference)),
        Err(_)
            if environment.frame.event_spell
                && start
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
                && start
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("spell")) =>
        {
            *cursor = start;
            cursor.enter("condition.sentence.object.cast-record-spell");
            cursor.consume_phrase(&["that", "spell"])?;
            Ok(ConditionPronounAntecedentOrObject::Antecedent(
                ConditionPronounAntecedent::EventSpell,
            ))
        }
        Err(failure) => Err(failure),
    }
}

/// A condition subject: a permanent reference, or an antecedent outside the
/// permanent scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionPronounAntecedentOrObject {
    Object(PermanentEffectReference),
    Antecedent(ConditionPronounAntecedent),
}

/// The one object every atom of a condition is about, when they share it
/// (`As long as this creature is enchanted or equipped`): the antecedent a
/// following `it` names in the same sentence. `None` when an atom is about
/// another object, a player or no object.
pub(in crate::oracle::canonical) fn condition_object_antecedent(
    condition: &super::ConditionNode,
) -> Option<PermanentEffectReference> {
    match condition {
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node)) => {
            match node.object {
                super::ConditionObjectReference::Permanent(reference)
                    if singular_reference(reference) =>
                {
                    Some(reference)
                }
                _ => None,
            }
        }
        // `As long as this creature's power is 5 or greater`: a comparison
        // of one object's numeric property with a fixed number is about
        // that object as much as a predicate over it is.
        super::BooleanConditionNode::Atom(super::ConditionAtom::Compare(comparison)) => {
            compared_object(comparison)
        }
        super::BooleanConditionNode::Atom(_) => None,
        super::BooleanConditionNode::Not(inner) => condition_object_antecedent(inner),
        // `During your turn, as long as Kaito has a loyalty counter on him,
        // he's ...`: a conjoined turn proposition (CR 500.1) is about no
        // object, so the object the other conjuncts share stays the
        // antecedent. A disjunction keeps every operand.
        super::BooleanConditionNode::And(operands)
            if operands.iter().any(turn_proposition) && !operands.iter().all(turn_proposition) =>
        {
            let about_objects = operands
                .iter()
                .filter(|operand| !turn_proposition(operand))
                .cloned()
                .collect::<Vec<_>>();
            condition_object_antecedent(&super::BooleanConditionNode::And(about_objects))
        }
        super::BooleanConditionNode::And(operands) | super::BooleanConditionNode::Or(operands) => {
            let (first, rest) = operands.split_first()?;
            let reference = condition_object_antecedent(first)?;
            rest.iter()
                .all(|operand| condition_object_antecedent(operand) == Some(reference))
                .then_some(reference)
        }
    }
}

/// `it's [not] your turn` / `during your turn` (CR 500.1): a proposition
/// about whose turn it is, which names no object.
fn turn_proposition(condition: &super::ConditionNode) -> bool {
    match condition {
        super::BooleanConditionNode::Atom(super::ConditionAtom::TurnOwnership(_)) => true,
        super::BooleanConditionNode::Not(inner) => turn_proposition(inner),
        _ => false,
    }
}

/// The one object a comparison reads: a numeric property of one object
/// compared with a fixed number. A count over the cards exiled with the
/// source (`three or more cards exiled with this creature`, `four or more
/// card types among cards exiled with this creature`, CR 607.2a) names the
/// source as its only singular object; compared with one (`a card is exiled
/// with this land`) it may mean that card, so it names none. Any other
/// operand pair names no object.
fn compared_object(comparison: &super::ConditionComparison) -> Option<PermanentEffectReference> {
    let object_of = |number: &super::ConditionNumber| match number {
        super::ConditionNumber::Expression(NumericExpression::Quantity(quantity))
            if linked_exile_quantity(quantity) =>
        {
            Some(PermanentEffectReference::Source(
                super::LocalObjectReference::SourceSelf,
            ))
        }
        super::ConditionNumber::Expression(
            NumericExpression::ObjectProperty { object, .. }
            | NumericExpression::CountCounters { object, .. },
        ) => Some(PermanentEffectReference::Source(*object)),
        super::ConditionNumber::Expression(NumericExpression::PermanentCount(count)) => {
            attachment_count_host(&count.predicate)
        }
        _ => None,
    };
    match (&comparison.left, &comparison.right) {
        // `an Aura is attached to this creature`: `it` may mean that Aura.
        (
            super::ConditionNumber::Expression(NumericExpression::PermanentCount(_)),
            super::ConditionNumber::Integer(1),
        ) if comparison.operator == super::NumericComparisonOperator::GreaterThanOrEqual => None,
        (
            super::ConditionNumber::Expression(NumericExpression::Quantity(quantity)),
            super::ConditionNumber::Integer(1),
        ) if matches!(**quantity, super::NumericQuantity::LinkedExileCards { .. }) => None,
        (object, super::ConditionNumber::Integer(_))
        | (super::ConditionNumber::Integer(_), object) => object_of(object),
        _ => None,
    }
}

/// The object whose attachments a count counts (`this creature is enchanted by
/// exactly one Aura`, CR 303.4, 301.5): the sentence is about that object, the
/// attachments are its counted complement.
fn attachment_count_host(predicate: &ObjectPredicate) -> Option<PermanentEffectReference> {
    let ObjectPredicate::Intersection(operands) = predicate else {
        return None;
    };
    operands.iter().find_map(|operand| match operand {
        ObjectPredicate::Relation(super::ObjectRelation::Related(super::RelatedObject {
            kind: super::ObjectRelationKind::AttachedTo,
            anchor: super::RelationAnchor::Object(reference @ PermanentEffectReference::Source(_)),
        })) => Some(*reference),
        _ => None,
    })
}

/// Whether the quantity measures only the cards exiled with the source.
fn linked_exile_quantity(quantity: &super::NumericQuantity) -> bool {
    match quantity {
        super::NumericQuantity::LinkedExileCards { .. } => true,
        super::NumericQuantity::Aggregate(node) => {
            matches!(node.objects, super::AggregateObjects::LinkedExile(_))
        }
        _ => false,
    }
}

/// `it` as the subject after a leading condition about one object (`As long
/// as this creature is equipped, it gets +1/+1`; `As long as enchanted
/// creature is red, it has ...`): the source or the permanent it is attached
/// to that every atom of the condition reads. `Ok(None)` when no pronoun
/// subject starts; a pronoun without such a condition antecedent is a
/// committed diagnostic, never the source by default.
pub(in crate::oracle::canonical) fn recognize_condition_pronoun_subject(
    cursor: &mut OracleTokenCursor<'_>,
    condition: Option<&super::ConditionNode>,
) -> MachineResult<Option<PermanentEffectReference>> {
    let Some(condition) = condition else {
        return Ok(None);
    };
    // `it`, or the gendered `he` / `she` of the same lexicon row.
    if !cursor.peek().is_some_and(super::singular_subject_pronoun) {
        return Ok(None);
    }
    cursor.enter("static.condition-antecedent.pronoun");
    let reference = condition_object_antecedent(condition)
        .filter(|reference| {
            matches!(
                reference,
                PermanentEffectReference::Source(_) | PermanentEffectReference::Attached(_)
            )
        })
        .ok_or_else(|| {
            cursor.fail("a leading condition about the source or its attached permanent for `it`")
        })?;
    let raw = cursor.peek().unwrap_or("it").to_string();
    cursor.consume(&raw)?;
    Ok(Some(reference))
}

/// The nominal and number of an object nominal surface, or `None` when it
/// is not a registered nominal (`creatures` is plural, `creature` singular).
pub(in crate::oracle::canonical) fn nominal_number(
    raw: &str,
) -> Option<(TargetNominal, GrammaticalNumber)> {
    let nominal = registered_nominal(raw)?;
    let singular = lookup_card_type(raw, AcceptedForms::SingularOnly).is_some()
        || lookup_object_domain(raw, AcceptedForms::SingularOnly).is_some();
    Some((
        nominal,
        if singular {
            GrammaticalNumber::Singular
        } else {
            GrammaticalNumber::Plural
        },
    ))
}

/// `token` / `tokens`: the created-token nominal and its number.
fn token_nominal_number(raw: &str) -> Option<GrammaticalNumber> {
    if lookup_object_characteristic(raw, AcceptedForms::SingularOnly)
        == Some(ObjectCharacteristic::Token)
    {
        Some(GrammaticalNumber::Singular)
    } else if lookup_object_characteristic(raw, AcceptedForms::SingularOrPlural)
        == Some(ObjectCharacteristic::Token)
    {
        Some(GrammaticalNumber::Plural)
    } else {
        None
    }
}

/// The head of an object-set reference at the cursor: its token width, the
/// number it states, the nominal it names (`None` for a pronoun or the token
/// noun) and whether it is the created-token noun.
struct ObjectSetHead {
    width: usize,
    number: GrammaticalNumber,
    nominal: Option<TargetNominal>,
    tokens: bool,
    /// `the chosen NOUNs`: the set must be one the program declared or a
    /// choice selected, never created tokens or a re-read collection.
    chosen: bool,
}

fn object_set_head(cursor: &OracleTokenCursor<'_>) -> Option<ObjectSetHead> {
    let word = |offset: usize| {
        cursor
            .peek_ahead(offset)
            .map(|raw| raw.to_ascii_lowercase())
    };
    let plural_pronoun = |width: usize| ObjectSetHead {
        width,
        number: GrammaticalNumber::Plural,
        nominal: None,
        tokens: false,
        chosen: false,
    };
    // `each of them` / `each of those NOUNs`: each member of the same set
    // (CR 608.2c); an action on a set already acts on each member.
    let first = word(0)?;
    let (prefix, determiner) = match (first.as_str(), word(1).as_deref(), word(2).as_deref()) {
        ("each", Some("of"), Some("them")) => return Some(plural_pronoun(3)),
        ("each", Some("of"), Some("those")) => (2, "those"),
        // `they` and its object form `them` (`Untap them.`, `gain control
        // of them`) name the same set (CR 608.2c).
        ("they" | "them", _, _) => return Some(plural_pronoun(1)),
        ("those", _, _) => (0, "those"),
        ("that", _, _) => (0, "that"),
        // `the chosen creatures`: the objects a choice selected or the
        // program declared (CR 608.2c, 608.2d).
        ("the", Some("chosen"), _) => (1, "the chosen"),
        ("the", _, _) => (0, "the"),
        _ => return None,
    };
    let noun = cursor
        .token_slice(
            cursor.position() + prefix + 1,
            cursor.position() + prefix + 2,
        )
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")?
        .raw
        .clone();
    if let Some(number) = token_nominal_number(&noun).filter(|_| determiner != "the chosen") {
        // `that token` / `the token` / `those tokens` / `the tokens`.
        let agrees = match determiner {
            "that" => number == GrammaticalNumber::Singular,
            "those" => number == GrammaticalNumber::Plural,
            _ => true,
        };
        // `the token created this way` (CR 701.36a populate, 111.1): the
        // participle restates the creation the antecedent already is.
        let created_this_way = word(prefix + 2).as_deref() == Some("created")
            && word(prefix + 3).as_deref() == Some("this")
            && word(prefix + 4).as_deref() == Some("way");
        return agrees.then_some(ObjectSetHead {
            width: prefix + 2 + if created_this_way { 3 } else { 0 },
            number,
            nominal: None,
            tokens: true,
            chosen: false,
        });
    }
    // `those creatures`: only the plural demonstrative opens a nominal set
    // reference; `that creature` / `the creature` stay singular anaphors.
    let (nominal, number) = nominal_number(&noun)?;
    (matches!(determiner, "those" | "the chosen") && number == GrammaticalNumber::Plural).then_some(
        ObjectSetHead {
            width: prefix + 2,
            number,
            nominal: Some(nominal),
            tokens: false,
            chosen: determiner == "the chosen",
        },
    )
}

/// True when `failure` is an unresolved antecedent of a demonstrative
/// object reference (`that creature`, `those creatures`, `that token`): the
/// reference was read and no proven antecedent has its nominal or number.
pub(in crate::oracle::canonical) fn demonstrative_binding_failure(
    failure: &super::super::MachineFailure,
) -> bool {
    matches!(
        failure.state,
        "permanent.subject.nominal-anaphor.antecedent"
            | "permanent.subject.object-set-anaphor.antecedent"
            | "permanent.subject.object-set-anaphor.nominal"
    )
}

/// Lexical lookahead for an object-set reference (`they`, `those
/// creatures`, `each of them`, `that token`, `the tokens`). It proves no
/// binding.
pub(in crate::oracle::canonical) fn object_set_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    object_set_head(cursor).is_some()
}

/// Resolves an object-set reference against the set the preceding action
/// declared or produced (CR 608.2c). The stated number must be the
/// producer's: `those creatures` never names one declared target, `that
/// token` never names several created tokens. The nominal must follow from
/// the declared selector, or name the created tokens.
pub(in crate::oracle::canonical) fn recognize_object_set_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<super::PermanentOperandNode> {
    cursor.enter("permanent.subject.object-set-anaphor");
    let head = object_set_head(cursor)
        .ok_or_else(|| cursor.fail("`they`, `those NOUNs`, `each of them` or `that token`"))?;
    // A pronoun states no noun: the registry's plural antecedent types it.
    // When the preceding action declared or named players (`Choose two
    // target players. Each of them ...`), the pronoun is their distributive
    // performer; this object reader rejects it without committing, so the
    // clause's performer reader claims it (CR 608.2c).
    if head.nominal.is_none()
        && !head.tokens
        && !head.chosen
        && let Some(PluralAntecedent::Players(players)) = environment.plural_antecedent()
        && !players.members.single_player()
    {
        cursor.enter("permanent.subject.object-set-anaphor.player-set");
        return Err(cursor.fail(PLAYER_SET_FOR_OBJECT_SET));
    }
    // `for each creature token ..., create a token that's a copy of that
    // token`: without created tokens to name, the noun names the singular
    // object antecedent described as a token (CR 111.1, 608.2c).
    if head.tokens
        && head.number == GrammaticalNumber::Singular
        && !matches!(
            environment.plural_antecedent(),
            Some(PluralAntecedent::Objects(set)) if set.tokens
        )
        && let Some(object) = &environment.object
        && object.reference
            != PermanentEffectReference::Observed(super::TypedObservedEventObject::CreatedTokens)
        // A token that left the battlefield is no operand (CR 111.7).
        && !environment
            .frame
            .event_object
            .as_ref()
            .is_some_and(|slot| slot.departed && slot.reference == object.reference)
        && object
            .selector
            .as_ref()
            .is_some_and(selector_describes_token)
    {
        cursor.enter("permanent.subject.object-set-anaphor.described-token");
        let reference = object.reference;
        cursor.advance_to(cursor.position() + head.width)?;
        return Ok(super::PermanentOperandNode::BoundReference(reference));
    }
    cursor.enter("permanent.subject.object-set-anaphor.antecedent");
    // The set the preceding action produced is the nearest antecedent; the
    // objects a batch event recorded answer only when no action produced
    // one (CR 603.2c, 608.2c).
    let set = match environment.plural_antecedent() {
        Some(PluralAntecedent::Objects(set)) => set,
        _ => {
            return Err(cursor.fail("an object set the preceding action declared or produced"));
        }
    };
    // A stated noun the nearer produced set cannot answer (`create a 1/1
    // Insect token, then put ... counters on it equal to the greatest mana
    // value among those cards`) names the batch the event recorded when
    // that set answers it in number and noun (CR 603.2c, 608.2c). A pronoun
    // states no noun and keeps the nearest antecedent.
    let set = match (head.nominal, environment.frame.event_objects.as_ref()) {
        (Some(nominal), Some(event_set))
            if !head.tokens
                && !head.chosen
                && !object_set_answers_nominal(set, head.number, nominal)
                && object_set_answers_nominal(event_set, head.number, nominal) =>
        {
            event_set
        }
        _ => set,
    };
    cursor.require(
        set.number == head.number,
        match head.number {
            GrammaticalNumber::Singular => PLURAL_SET_FOR_SINGULAR,
            _ => "a plural antecedent; the preceding action declared or produced one object",
        },
    )?;
    cursor.enter("permanent.subject.object-set-anaphor.nominal");
    cursor.require(
        !head.tokens || set.tokens,
        "tokens the preceding action created for `token`",
    )?;
    cursor.require(
        !head.chosen
            || matches!(
                set.denotes,
                ObjectSetDenotation::Bound(PermanentEffectReference::TargetSet(_))
            ),
        "objects a choice selected or the program declared for `the chosen NOUNs`",
    )?;
    if let Some(nominal) = head.nominal {
        cursor.require(
            set.selector
                .as_ref()
                .is_some_and(|selector| selector_names_nominals(selector, &[nominal])),
            "a nominal implied by the declared selector of the preceding object set",
        )?;
    }
    cursor.advance_to(cursor.position() + head.width)?;
    Ok(set.denotes.operand())
}

/// Whether every object a predicate admits is described as a token.
fn predicate_describes_token(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::IsToken => true,
        ObjectPredicate::Intersection(members) => members.iter().any(predicate_describes_token),
        _ => false,
    }
}

/// Whether every object a selector admits is described as a token.
fn selector_describes_token(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate_describes_token(predicate)
        }
        _ => false,
    }
}

/// Whether an object set answers a nominal head of the stated number: the
/// same number, and a noun its selector implies (`selector_names_nominals`).
fn object_set_answers_nominal(
    set: &ObjectSetAntecedent,
    number: GrammaticalNumber,
    nominal: TargetNominal,
) -> bool {
    set.number == number
        && set
            .selector
            .as_ref()
            .is_some_and(|selector| selector_names_nominals(selector, &[nominal]))
}

/// The token width of a plural object-set head that a reciprocal predicate
/// (`... fight each other`) may take as its subject: `those NOUNs` or
/// `they`. A created-token head and a singular head are not reciprocal
/// subjects. Lexical lookahead only; it proves no binding.
pub(in crate::oracle::canonical) fn reciprocal_object_pair_head_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    let head = object_set_head(cursor)?;
    (head.number == GrammaticalNumber::Plural && !head.tokens && (head.width <= 2 || head.chosen))
        .then_some(head.width)
}

/// The diagnostic of a reciprocal subject without exactly two members.
pub(in crate::oracle::canonical) const RECIPROCAL_PAIR_MISSING: &str = "exactly two singular objects the program declared as targets, the members a reciprocal `each other` relates (CR 608.2c, 701.12a)";

/// The diagnostic of a reciprocal subject after a produced set.
pub(in crate::oracle::canonical) const RECIPROCAL_PAIR_SET: &str = "two individually declared objects for `each other`; the preceding action produced a set whose members are not named one by one";

/// The two members a plural reference names when a reciprocal predicate
/// relates them to each other (`Choose target creature you control and
/// target creature you don't control. ... Then those creatures fight each
/// other`, CR 608.2c, 701.12a): the program's exactly two declared singular
/// permanent targets, in declaration order, each following from the stated
/// nominal. A set the immediately preceding action produced is the nearer
/// plural antecedent, whose members are not named one by one, so it is
/// refused rather than skipped; any other count is a committed diagnostic.
pub(in crate::oracle::canonical) fn resolve_reciprocal_object_pair(
    environment: &BindingEnvironment,
    nominal: Option<TargetNominal>,
) -> Result<(PermanentEffectReference, PermanentEffectReference), &'static str> {
    if environment
        .objects
        .as_ref()
        .is_some_and(|set| set.number == GrammaticalNumber::Plural)
    {
        return Err(RECIPROCAL_PAIR_SET);
    }
    let [first, second] = environment.declared_objects.as_slice() else {
        return Err(RECIPROCAL_PAIR_MISSING);
    };
    if let Some(nominal) = nominal
        && !(selector_names_nominals(&first.selector, &[nominal])
            && selector_names_nominals(&second.selector, &[nominal]))
    {
        return Err("a nominal implied by the declared selector of both related objects");
    }
    Ok((
        PermanentEffectReference::Target(first.binding),
        PermanentEffectReference::Target(second.binding),
    ))
}

/// Reads the plural subject of a reciprocal predicate (`those creatures`,
/// `they`) and resolves its two members (`resolve_reciprocal_object_pair`).
/// The parent owns the predicate and its `each other` object.
pub(in crate::oracle::canonical) fn recognize_reciprocal_object_pair(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<(PermanentEffectReference, PermanentEffectReference)> {
    cursor.enter("permanent.subject.reciprocal-pair");
    let head = object_set_head(cursor)
        .filter(|head| head.number == GrammaticalNumber::Plural && !head.tokens)
        .ok_or_else(|| cursor.fail("`those NOUNs` or `they` relating two objects"))?;
    cursor.enter("permanent.subject.reciprocal-pair.antecedent");
    let pair = resolve_reciprocal_object_pair(environment, head.nominal)
        .map_err(|expected| cursor.fail(expected))?;
    cursor.advance_to(cursor.position() + head.width)?;
    Ok(pair)
}

/// Lexical lookahead for `that NOUN's power|toughness|mana value` and the
/// source's own `this NOUN's power|toughness`.
pub(in crate::oracle::canonical) fn bound_object_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let possessive_property = |offset: usize| {
        cursor
            .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
            .first()
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
            && cursor.peek_ahead(offset + 1).is_some_and(|raw| {
                raw.eq_ignore_ascii_case("power") || raw.eq_ignore_ascii_case("toughness")
            })
    };
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        return possessive_property(1);
    }
    if participle_property_starts(cursor) {
        return true;
    }
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .token_slice(cursor.position() + 1, cursor.position() + 2)
            .first()
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
        && cursor.peek_ahead(2).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("power")
                || raw.eq_ignore_ascii_case("toughness")
                || raw.eq_ignore_ascii_case("mana")
        })
}

/// The numeric read of one property of a singular bound object (CR 208,
/// 202.3). A declared target keeps the declared-slot property, validated
/// against its selector when lowered (`required_nominal`); the ability source
/// reads its own power and toughness; any other singular object the binding
/// environment names is read live while it is the same object, else as last
/// known information (CR 400.7, 608.2h).
pub(in crate::oracle::canonical) fn bound_object_numeric_property(
    reference: PermanentEffectReference,
    property: SelectorNumericProperty,
    required_nominal: ObjectPredicate,
) -> Result<NumericExpression, &'static str> {
    if !singular_reference(reference) {
        return Err(PLURAL_SET_FOR_SINGULAR);
    }
    Ok(match (reference, property) {
        (PermanentEffectReference::Target(binding), _) => {
            NumericExpression::QualifiedTargetProperty {
                object: binding,
                required_nominal,
                property,
            }
        }
        (PermanentEffectReference::Source(source), SelectorNumericProperty::Power) => {
            NumericExpression::ObjectProperty {
                object: source,
                property: super::NumericObjectProperty::Power,
            }
        }
        (PermanentEffectReference::Source(source), SelectorNumericProperty::Toughness) => {
            NumericExpression::ObjectProperty {
                object: source,
                property: super::NumericObjectProperty::Toughness,
            }
        }
        (PermanentEffectReference::Source(_), SelectorNumericProperty::ManaValue) => {
            return Err("a mana-value read the runtime records for this object");
        }
        (object, property) => NumericExpression::BoundObjectProperty { object, property },
    })
}

/// The genitive `that NOUN's power|toughness|mana value` (CR 208, 202.3):
/// the property of the object the environment names with that nominal,
/// resolved by the shared nominal resolver for its last known information.
/// `that spell's mana value` in a cast trigger is the cast record's value.
pub(in crate::oracle::canonical) fn recognize_bound_object_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<NumericExpression> {
    if participle_property_starts(cursor) {
        return recognize_participle_object_property(cursor, environment);
    }
    cursor.enter("numeric.genitive.reference");
    let source = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"));
    cursor.consume(if source { "this" } else { "that" })?;
    cursor.enter("numeric.genitive.nominal");
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    if source {
        // `this creature's power`: the ability source's own power or
        // toughness, live or as last known information (CR 608.2h).
        cursor.enter("numeric.genitive.source-property");
        let property = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
            Some("power") => super::NumericObjectProperty::Power,
            Some("toughness") => super::NumericObjectProperty::Toughness,
            _ => return Err(cursor.fail("`power` or `toughness` of the ability source")),
        };
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
        return Ok(NumericExpression::ObjectProperty {
            object: super::LocalObjectReference::SourceSelf,
            property,
        });
    }
    cursor.enter("numeric.genitive.property");
    let property = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("power"))
    {
        cursor.consume("power")?;
        SelectorNumericProperty::Power
    } else if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("toughness"))
    {
        cursor.consume("toughness")?;
        SelectorNumericProperty::Toughness
    } else {
        cursor.consume_phrase(&["mana", "value"])?;
        SelectorNumericProperty::ManaValue
    };
    cursor.enter("numeric.genitive.antecedent");
    // `that spell's mana value`: the spell the cast record binds, unless a
    // lexical spell target of the program has that nominal.
    if environment.frame.spell_mana_value_recorded()
        && nominal == TargetNominal::Domain(ObjectKind::Spell)
        && property == SelectorNumericProperty::ManaValue
        && !environment.object.as_ref().is_some_and(|antecedent| {
            matches!(antecedent.reference, PermanentEffectReference::Target(_))
                && antecedent_names(antecedent, &[nominal])
        })
    {
        return Ok(NumericExpression::EventValue(
            super::EventNumericBinding::CastSpellManaValue,
        ));
    }
    // `you may sacrifice another creature. If you do, ... that creature's
    // power`: the object the outcome's producing instruction selected or
    // moved, read as it last existed (CR 603.12, 608.2c, 608.2h).
    if let Some(reference) = prior_step_property_antecedent(environment, &[nominal]) {
        return bound_object_numeric_property(reference, property, nominal.as_predicate())
            .map_err(|expected| cursor.fail(expected));
    }
    let reference = match resolve_condition_antecedent(environment, &[nominal]) {
        Ok(reference) => reference,
        // `Sacrifice another creature: Draw X cards, where X is that
        // creature's power`: the object a cost of this activation paid
        // with, the farthest producer (CR 602.2b, 608.2h).
        Err(expected) => {
            // `Return target Elf card from your graveyard to your hand. You
            // gain life equal to that card's power`: the one card a card
            // zone change of this program declared and moved, read by its
            // characteristics wherever the move put it (CR 115.1, 608.2c).
            if expected != PLURAL_SET_FOR_SINGULAR
                && let Some(reference) = moved_card_target_reference(environment, nominal)
            {
                return bound_object_numeric_property(reference, property, nominal.as_predicate())
                    .map_err(|expected| cursor.fail(expected));
            }
            return cost_paid_antecedent(environment, &[nominal], expected)
                .map(|slot| slot.property(property))
                .ok_or_else(|| {
                    cursor.fail("a preceding target or an event object with this nominal")
                });
        }
    };
    // An event's observed object is read only where the runtime records it.
    if let PermanentEffectReference::Observed(observed) = reference {
        cursor.require(
            matches!(
                observed,
                TypedObservedEventObject::EventPermanent
                    | TypedObservedEventObject::EnteringPermanent
                    | TypedObservedEventObject::MovedOntoBattlefield
                    | TypedObservedEventObject::CombatCounterpart
            ),
            "a preceding target or an event object with this nominal",
        )?;
    }
    bound_object_numeric_property(reference, property, nominal.as_predicate())
        .map_err(|expected| cursor.fail(expected))
}

/// Lexical lookahead for `the VERBed NOUN's power|toughness|mana value`
/// (`the sacrificed creature's power`, `the exiled card's mana value`): a
/// definite description of an object an action selected or moved.
fn participle_property_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        && cursor
            .peek_ahead(1)
            .and_then(super::ActionResultVerb::from_word)
            .is_some()
        && cursor
            .token_slice(cursor.position() + 2, cursor.position() + 3)
            .first()
            .is_some_and(|token| token.token_type == "possessiveTypeWord")
        && cursor.peek_ahead(3).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("power")
                || raw.eq_ignore_ascii_case("toughness")
                || (raw.eq_ignore_ascii_case("mana")
                    && cursor
                        .peek_ahead(4)
                        .is_some_and(|next| next.eq_ignore_ascii_case("value")))
        })
}

/// `the VERBed NOUN's PROPERTY` (CR 608.2c, 608.2h): the property of the one
/// object an earlier action of this program VERBed, when its selection
/// guarantees the nominal; read as last known information once it left the
/// battlefield. `the sacrificed|tapped NOUN's PROPERTY` without such an
/// action keeps its reading as the permanent sacrificed or tapped to pay a
/// cost of this ability (`recognize_sacrificed_cost_object_property`). Any other
/// participle without a producing action is a committed diagnostic.
fn recognize_participle_object_property(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<NumericExpression> {
    let start = cursor.clone();
    cursor.enter("numeric.participle.reference");
    cursor.consume("the")?;
    let verb = cursor
        .peek()
        .and_then(super::ActionResultVerb::from_word)
        .ok_or_else(|| cursor.fail("the past participle of an object-producing verb"))?;
    let participle = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&participle)?;
    cursor.enter("numeric.participle.nominal");
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain nominal"))?;
    cursor.enter("numeric.participle.property");
    let property = super::recognize_selector_numeric_property(cursor)?;
    cursor.enter("numeric.participle.antecedent");
    // The one producer order of a participle (`participle_producer`): an
    // action of this program, else an outcome's producing instruction.
    match super::participle_producer(environment, verb, nominal) {
        Some(reference) => {
            bound_object_numeric_property(reference, property, nominal.as_predicate())
                .map_err(|expected| cursor.fail(expected))
        }
        // A cost of this ability is the other producer of `the
        // sacrificed|tapped NOUN's PROPERTY` and of `the
        // discarded|exiled|revealed card's PROPERTY` (`cost_paid_object.rs`):
        // card composition binds it to that cost or fails explicitly.
        None if super::CostObjectAction::from_participle(verb).is_some() => {
            if let Some(expected) = participle_card_target_conflict(environment, verb) {
                return Err(cursor.fail(expected));
            }
            *cursor = start;
            super::recognize_sacrificed_cost_object_property(cursor)
        }
        None => Err(cursor.fail(PARTICIPLE_WITHOUT_PRODUCER)),
    }
}

/// The diagnostic of `the VERBed NOUN's PROPERTY` without a producer.
const PARTICIPLE_WITHOUT_PRODUCER: &str = "an earlier action of this program that selected or moved exactly one object of this nominal with this verb";

/// `the exiled card` while the program declared a card target of a card
/// zone change (`Exile target creature card from your graveyard. ... the
/// exiled card's toughness`): that declared card, not a card a cost paid
/// with, may be the one the participle restates, and no reader of it
/// exists yet. The read is refused instead of being bound to a cost.
pub(in crate::oracle::canonical) fn participle_card_target_conflict(
    environment: &BindingEnvironment,
    verb: super::ActionResultVerb,
) -> Option<&'static str> {
    (verb == super::ActionResultVerb::Exiled && environment.card_target.is_some()).then_some(
        "exactly one producer of the exiled card; a card target this program declared is not read as a cost-paid card",
    )
}

/// Reads a clause's arguments with `subject` as the clause subject of the
/// installed environment, then restores the enclosing environment.
/// Reads a predicate of one member of a distributive plural subject: the
/// member is the clause subject, and a plural `their` names it as `its`
/// would a singular subject (CR 608.2c). The parent owns the iteration.
pub(in crate::oracle::canonical) fn with_distributive_member_subject<T>(
    cursor: &mut OracleTokenCursor<'_>,
    member: PermanentEffectReference,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.subject = Some(member);
    environment.distributive_subject = true;
    with_installed_environment(cursor, environment, read)
}

pub(in crate::oracle::canonical) fn with_clause_subject<T>(
    cursor: &mut OracleTokenCursor<'_>,
    subject: Option<PermanentEffectReference>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.subject = subject;
    with_installed_environment(cursor, environment, read)
}

/// The producer registration contract: a parent that produced or recorded
/// exactly one object (an embedded trigger's event object, a reflexive
/// ability's producer, a card a frame put onto the battlefield) reads its
/// child with that object as the singular lexical antecedent, with the
/// selector its production guarantees. `it`, `its PROPERTY`, `that NOUN`
/// and `that SUBTYPE` then resolve against it by that selector (a nominal
/// it does not guarantee keeps its committed diagnostic). The parent owns
/// the object's lowering; nothing here declares or binds it.
// The registration API other producers (embedded triggers, event
// objects) call; it has no caller of its own in this module yet.
#[allow(dead_code)]
pub(in crate::oracle::canonical) fn with_registered_antecedent<T>(
    cursor: &mut OracleTokenCursor<'_>,
    reference: PermanentEffectReference,
    selector: Option<TargetSelector>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.local_object_scope = true;
    environment.object = Some(ObjectSubjectAntecedent {
        reference,
        selector,
    });
    with_installed_environment(cursor, environment, read)
}

/// The plural form of [`with_registered_antecedent`]: a parent that
/// produced a set of objects (`those creatures`, `they`, `each of them`)
/// reads its child with that set as the object-set antecedent.
// The registration API other producers (embedded triggers, event
// objects) call; it has no caller of its own in this module yet.
#[allow(dead_code)]
pub(in crate::oracle::canonical) fn with_registered_object_set<T>(
    cursor: &mut OracleTokenCursor<'_>,
    set: ObjectSetAntecedent,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let mut environment = installed_binding_environment(cursor);
    environment.objects = Some(set);
    with_installed_environment(cursor, environment, read)
}

/// The one resolver a condition reader calls for a pronoun subject (`If
/// it's a creature`, `if it had counters on it`, `If it's a land card`):
/// the program's proven permanent antecedent first, read for its last known
/// information (CR 608.2h); otherwise the antecedents outside the permanent
/// scope (`resolve_condition_pronoun`): a declared spell or `any target`
/// slot, the one object an earlier action selected or moved, the event's
/// subject, the cast record's spell. A plural set and a missing antecedent
/// keep distinct diagnostics; nothing is guessed.
#[allow(dead_code)]
pub(in crate::oracle::canonical) fn resolve_condition_subject_pronoun(
    environment: &BindingEnvironment,
) -> Result<ConditionPronounAntecedentOrObject, &'static str> {
    if let Some(object) = environment.object.as_ref() {
        return singular_reference(object.reference)
            .then_some(ConditionPronounAntecedentOrObject::Object(object.reference))
            .ok_or(PLURAL_SET_FOR_SINGULAR);
    }
    match resolve_condition_pronoun(environment) {
        Ok(antecedent) => Ok(ConditionPronounAntecedentOrObject::Antecedent(antecedent)),
        Err(_)
            if environment
                .objects
                .as_ref()
                .is_some_and(|set| set.number == GrammaticalNumber::Plural) =>
        {
            Err(PLURAL_SET_FOR_SINGULAR)
        }
        Err(expected) => Err(expected),
    }
}

/// Reads with `antecedent` as the singular object antecedent when one is
/// proven, else with the installed environment unchanged. A postposed
/// `where X is its power` reads the object of the clause it closes.
pub(in crate::oracle::canonical) fn with_object_antecedent<T>(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<ObjectSubjectAntecedent>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let Some(antecedent) = antecedent else {
        return read(cursor);
    };
    let mut environment = installed_binding_environment(cursor);
    // The closed clause's object is what a possessive `its` names first.
    // It replaces the lexical antecedent only when it is itself a declared
    // target (whose selector a nominal anaphor follows from); a source or
    // event subject keeps the earlier target reachable for `that NOUN`
    // (`Destroy target artifact. This creature gets +X/+0 ..., where X is
    // that artifact's mana value.`).
    environment.subject = Some(antecedent.reference);
    if environment.object.is_none()
        || matches!(antecedent.reference, PermanentEffectReference::Target(_))
    {
        environment.object = Some(antecedent);
    }
    with_installed_environment(cursor, environment, read)
}

/// Reads a damage clause with the subject its source operand denotes
/// ([`damage_source_subject`]). When that subject is the single target the
/// action itself declares, its selector is registered with it, so `that
/// player` after `target creature an opponent controls deals ...` names
/// that creature's controller (CR 109.4) without a new declaration.
pub(in crate::oracle::canonical) fn with_damage_source_subject<T>(
    cursor: &mut OracleTokenCursor<'_>,
    source: &super::PermanentOperandNode,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> T,
) -> T {
    let subject = damage_source_subject(cursor, source);
    let declaration = match (source, subject) {
        (
            super::PermanentOperandNode::Targets(targets),
            Some(reference @ PermanentEffectReference::Target(_)),
        ) => targets.slots.first().map(|slot| ObjectSubjectAntecedent {
            reference,
            selector: Some(slot.selector.clone()),
        }),
        _ => None,
    };
    let mut environment = installed_binding_environment(cursor);
    environment.subject = subject;
    environment.subject_declaration = declaration;
    with_installed_environment(cursor, environment, read)
}

/// The clause subject a damage source operand denotes: the ability source,
/// a bound singular object, or the single target this action declares.
pub(in crate::oracle::canonical) fn damage_source_subject(
    cursor: &OracleTokenCursor<'_>,
    source: &super::PermanentOperandNode,
) -> Option<PermanentEffectReference> {
    match source {
        super::PermanentOperandNode::Reference(reference) => {
            Some(PermanentEffectReference::Source(*reference))
        }
        super::PermanentOperandNode::BoundReference(reference)
            if singular_reference(*reference) =>
        {
            Some(*reference)
        }
        super::PermanentOperandNode::Targets(targets)
            if targets.slots.len() == 1 && targets.slots[0].cardinality.maximum == 1 =>
        {
            cursor
                .binding_environment()
                .and_then(|environment| environment.effect_index)
                .map(|effect_index| {
                    PermanentEffectReference::Target(super::TargetBinding {
                        effect_index,
                        slot_index: 0,
                    })
                })
        }
        _ => None,
    }
}

/// Whether the cursor reads an action of an effect program, where an
/// earlier `choose` instruction of the same program may produce the value a
/// `the chosen ...` reference reads (CR 608.2d). The program lowering and
/// `contextual_binding` prove that producer. Outside a program (a static
/// ability, a trigger event pattern) such a reference has no resolution
/// producer, so its readers do not claim it.
pub(in crate::oracle::canonical) fn resolution_choice_in_scope(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .binding_environment()
        .is_some_and(|environment| environment.effect_index.is_some())
}

/// The environment the parent installed. A parent that installs none binds
/// nothing, so every reference then fails explicitly.
pub(in crate::oracle::canonical) fn installed_binding_environment(
    cursor: &OracleTokenCursor<'_>,
) -> BindingEnvironment {
    cursor.binding_environment().cloned().unwrap_or_default()
}

#[cfg(test)]
#[path = "binding_environment_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "antecedent_environment_tests.rs"]
mod antecedent_environment_tests;

#[cfg(test)]
#[path = "antecedent_producer_tests.rs"]
mod antecedent_producer_tests;

#[cfg(test)]
#[path = "antecedent_consumer_tests.rs"]
mod antecedent_consumer_tests;

#[cfg(test)]
#[path = "antecedent_producer_batch14_tests.rs"]
mod antecedent_producer_batch14_tests;

#[cfg(test)]
#[path = "antecedent_producer_batch15_tests.rs"]
mod antecedent_producer_batch15_tests;

#[cfg(test)]
#[path = "antecedent_registry_kind_tests.rs"]
mod antecedent_registry_kind_tests;
