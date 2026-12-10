//! Lowering of the choice-procedure frames (`automata/choice_procedure_frame.rs`)
//! into the engine's `choice_procedures` contract. Nothing here knows a card:
//! each frame composes the shared card choice, the pile choice and ordinary
//! card moves, or wraps two written programs in a villainous choice.
//!
//! ```text
//! Piles      PRODUCER                                  the observed cards V
//!            [choosePlayers {id: SEP, ...}]            `An opponent separates`
//!            chooseCards {id: SPLIT, player: SEPARATOR, from: V,
//!                         minimum: 0, maximum: countObjects(V)}
//!            [choosePlayers {id: PICK_PLAYER, ...}]    `An opponent chooses`
//!            choosePile  {id: PICK, player: CHOOSER,
//!                         piles: [SPLIT, V \ SPLIT]}
//!            moveCards   {cards: PICK, to: CHOSEN}
//!            moveCards   {cards: V \ PICK, to: REMAINDER}
//!
//! Villainous villainousChoice {players, bind, options: [{performer, effects}, ...]}
//! ```
//!
//! The second pile is the complement of the first within the observed
//! cards, so a pile may be empty (CR 700.3b). A face-down and face-up pile
//! hide information from the chooser, which the runtime does not model, so
//! that shape is refused here instead of approximated.
use super::super::*;

/// The binding of the player facing a villainous choice, for its programs.
const VILLAINOUS_FACING_BINDING: &str = "villainousFacing";

fn set_difference(left: Value, right: Value) -> Value {
    json!({ "kind": "setDifference", "left": left, "right": right })
}

/// `an opponent`: one opponent of the controller the controller chooses on
/// resolution (CR 608.2d), bound under `id` for the step that names them.
fn opponent_choice(id: &str) -> Value {
    json!({
        "kind": "choosePlayers",
        "id": id,
        "player": controller(),
        "candidates": { "kind": "opponentsOf", "player": controller() },
        "minimum": integer(1),
        "maximum": integer(1),
        "bindAs": id,
    })
}

/// The player of a pile step: the controller, or the opponent the step's
/// choice bound.
fn pile_actor(
    actor: PileActor,
    scope: &mut CardCollectionMemory,
    prefix: &str,
    effects: &mut Vec<Value>,
) -> Value {
    match actor {
        PileActor::Controller => controller(),
        PileActor::ChosenOpponent => {
            let id = scope.allocate_selection_id(prefix);
            effects.push(opponent_choice(&id));
            json!({ "kind": "boundValue", "id": id })
        }
    }
}

/// `put PILE DESTINATION`: the moves of one pile of cards to the written
/// destination. Only the zones a pile of ordinary cards reaches are lowered;
/// a battlefield entry carries entry policies of its own and fails here.
fn lower_pile_move(
    cursor: &mut OracleTokenCursor<'_>,
    scope: &mut CardCollectionMemory,
    destination: &CardMoveDestinationNode,
    cards: Value,
    effects: &mut Vec<Value>,
) -> MachineResult<()> {
    cursor.enter("lower.program.piles.destination");
    cursor.require(
        destination.zone != CardZoneName::Battlefield
            && !destination.tapped
            && destination.entering_counters.is_none()
            && !destination.transformed
            && destination.attached_to.is_none()
            && destination.attacking.is_none()
            && destination.origin.is_none()
            && destination.until.is_none()
            && !destination.origin_library
            && !destination.shuffle
            && (!destination.face_down || destination.zone == CardZoneName::Exile),
        "a hand, graveyard, exile or library destination without entry policies",
    )?;
    let player = match &destination.owner {
        CardMoveOwnerNode::Player(LocalPlayerReference::Controller) => controller(),
        CardMoveOwnerNode::EachCardOwner => {
            json!({ "kind": "ownerOf", "object": { "kind": "candidate" } })
        }
        CardMoveOwnerNode::Player(_) => {
            return Err(cursor.fail("the controller or each card's owner as the destination owner"));
        }
    };
    let mut to = json!({ "kind": destination.zone.ir_name(), "player": player });
    if destination.zone == CardZoneName::Exile {
        to["faceDown"] = json!(destination.face_down);
    }
    let mut cards = cards;
    let mut movement_order = None;
    if destination.zone == CardZoneName::Library {
        cursor.require(
            matches!(
                destination.position,
                Some(LibraryPosition::Top | LibraryPosition::Bottom)
            ),
            "a library placement on the top or bottom",
        )?;
        let (word, _) = destination
            .position
            .map(LibraryPosition::engine_position)
            .unwrap_or(("top", None));
        to["position"] = json!(word);
        match destination.order {
            Some(CollectionOrder::Random) => movement_order = Some(json!({ "kind": "random" })),
            Some(CollectionOrder::Chosen) => {
                let id = scope.allocate_selection_id("pileOrder");
                effects.push(json!({
                    "kind": "chooseOrder", "id": id, "player": controller(), "objects": cards,
                }));
                cards = decision_result(&id);
                movement_order = Some(json!({ "kind": "decisionOrder", "decisionId": id }));
            }
            None => {
                return Err(cursor.fail(
                    "an explicit ordering policy for the cards of a pile placed in a library",
                ));
            }
        }
    } else {
        cursor.require(
            destination.position.is_none() && destination.order.is_none(),
            "a library position only on a library destination",
        )?;
    }
    let mut movement = json!({ "kind": "moveCards", "cards": cards, "to": to });
    if let Some(order) = movement_order {
        movement["order"] = order;
    }
    effects.push(movement);
    Ok(())
}

/// `PRODUCER. ACTOR separates those cards into two piles. [CHOOSER chooses
/// one of those piles.] Put PILE DESTINATION and the other DESTINATION.`
/// The producer is lowered in the program's lexical scope, so the cards it
/// observed are the cards separated (CR 608.2c).
pub(in crate::oracle::canonical) fn lower_pile_procedure<E>(
    cursor: &mut OracleTokenCursor<'_>,
    piles: &PileProcedureNode,
    scope: &mut CardCollectionMemory,
    lower: &mut impl FnMut(
        &mut OracleTokenCursor<'_>,
        &EffectSequenceNode,
        &mut CardCollectionMemory,
    ) -> Result<LoweredEffectSequence, E>,
    program_failure: impl Fn(MachineFailure) -> E,
) -> Result<LoweredEffectSequence, E> {
    cursor.enter("lower.program.piles.shape");
    if piles.shape != PileShape::Two {
        return Err(program_failure(cursor.fail(
            "two piles (a face-down and a face-up pile hide cards from the chooser, which the runtime does not model)",
        )));
    }
    // The producer's last observing action records the cards it observed,
    // because the procedure reads them.
    scope.set_continuation_reads_cards(true);
    let produced = lower(cursor, &piles.producer, scope);
    scope.set_continuation_reads_cards(false);
    let mut produced = produced?;
    cursor.enter("lower.program.piles.cards");
    let observed = match scope.observed_view().cloned() {
        Some(observed) => observed,
        None => {
            return Err(program_failure(cursor.fail(
                "a sentence that observes the cards to separate (a look, reveal, mill, search or zone query)",
            )));
        }
    };
    let mut effects = Vec::new();
    let separator = pile_actor(piles.separator, scope, "pileSeparator", &mut effects);
    let split = scope.allocate_selection_id("pileSplit");
    effects.push(json!({
        "kind": "chooseCards",
        "id": split,
        "player": separator,
        "from": observed.clone(),
        "minimum": integer(0),
        "maximum": json!({ "kind": "countObjects", "objects": observed.clone() }),
    }));
    let chooser = pile_actor(piles.chooser, scope, "pileChooser", &mut effects);
    let pick = scope.allocate_selection_id("pileChoice");
    effects.push(json!({
        "kind": "choosePile",
        "id": pick,
        "player": chooser,
        "piles": [
            decision_result(&split),
            set_difference(observed.clone(), decision_result(&split)),
        ],
    }));
    let chosen = decision_result(&pick);
    let remainder = set_difference(observed, chosen.clone());
    lower_pile_move(cursor, scope, &piles.chosen, chosen, &mut effects)
        .map_err(&program_failure)?;
    lower_pile_move(cursor, scope, &piles.remainder, remainder, &mut effects)
        .map_err(&program_failure)?;
    produced.effects.extend(effects);
    // The piles are consumed here: no later sentence reads the observation.
    scope.clear_antecedent();
    Ok(produced)
}

/// `FACING faces a villainous choice \u{2014} OPTION, or OPTION.`: each
/// option is an isolated program (a facing player's option is that player's
/// own instruction), and the facing player picks one before either runs.
pub(in crate::oracle::canonical) fn lower_villainous_choice<E>(
    cursor: &mut OracleTokenCursor<'_>,
    choice: &VillainousChoiceNode,
    lower_isolated: &mut impl FnMut(
        &mut OracleTokenCursor<'_>,
        &EffectSequenceNode,
    ) -> Result<LoweredEffectSequence, E>,
    program_failure: impl Fn(MachineFailure) -> E,
) -> Result<LoweredEffectSequence, E> {
    cursor.enter("lower.program.villainous.facing");
    let mut declarations = Vec::new();
    let players = match &choice.facing {
        VillainousFacing::Players(players) => lower_player_set_reference(*players),
        // `target opponent`: the declaration is made as the ability is put
        // on the stack; the choice reads the declared player (CR 115.1).
        VillainousFacing::TargetPlayer(targets) => {
            let slot = match targets.slots.as_slice() {
                [slot] => slot,
                _ => {
                    return Err(program_failure(
                        cursor.fail("one declared player facing the villainous choice"),
                    ));
                }
            };
            let Some((id, candidates)) = lower_target_slot_candidates(slot) else {
                return Err(program_failure(
                    cursor.fail("a player target selector with a lowering"),
                ));
            };
            declarations.push(target_decision(id, candidates, 1, 1));
            chosen_target(id)
        }
    };
    let mut options = Vec::with_capacity(2);
    let mut option_declarations = Vec::new();
    for option in &choice.options {
        let lowered = lower_isolated(cursor, &option.body)?;
        cursor.enter("lower.program.villainous.option");
        if !lowered.decisions.is_empty() {
            // A declaration (a target) would be made once for both options.
            option_declarations.extend(lowered.decisions);
        }
        let performer = match option.performer {
            VillainousPerformer::Facing => "facing",
            VillainousPerformer::Controller => "controller",
        };
        options.push(json!({ "performer": performer, "effects": lowered.effects }));
    }
    cursor.enter("lower.program.villainous.declarations");
    if !option_declarations.is_empty() {
        return Err(program_failure(
            cursor.fail("villainous options without declarations of their own"),
        ));
    }
    Ok(LoweredEffectSequence {
        decisions: declarations,
        effects: vec![json!({
            "kind": "villainousChoice",
            "players": players,
            "bind": VILLAINOUS_FACING_BINDING,
            "options": options,
        })],
    })
}
