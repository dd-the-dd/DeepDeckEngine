//! The one lowering of the condition language (`automata/condition.rs`) to
//! the engine's condition IR.
//!
//! A program position (a sentence `If`, an intervening `if`) lowers with the
//! object bindings proven at that position (`lower_sentence_condition`);
//! every other parent lowers without them (`lower_condition`). An atom that
//! needs a binding its parent cannot supply is an explicit failure (at a
//! program position) or an `unsupportedCondition` the engine refuses (where
//! the parent's allow-list should already have refused it).
use super::super::*;

pub(in crate::oracle::canonical) fn lower_choice_binding(binding: ChoiceBinding) -> &'static str {
    match binding {
        ChoiceBinding::BasicLandType => "basicLandType",
        ChoiceBinding::CardName => "chosenCardName",
        // Binding identifiers are opaque links, not a second representation
        // of the parsed numeric amount. `OptionalLifePaymentNode.amount` owns
        // the actual cost while this stable name links the choice to uses.
        ChoiceBinding::OptionalLifePayment => "optionalLifePayment",
    }
}

/// Object bindings visible at the condition's position in the sequence.
pub(in crate::oracle::canonical) struct ConditionObjectBindings<'a> {
    pub permanent_targets: &'a [(TargetBinding, String)],
    pub card_targets: &'a [(TargetBinding, String)],
    /// The singular card result of the current card-collection scope.
    pub card_focus: Option<Value>,
    /// The binding that records whether the instruction just before the
    /// condition was performed (`If you can't`), when the program has one.
    pub previous_action_result: Option<String>,
}

/// Whether the condition reads the result of the previous instruction.
pub(in crate::oracle::canonical) fn sentence_condition_reads_previous_action(
    condition: &ConditionNode,
) -> bool {
    condition_any(condition, &ConditionAtom::reads_previous_action)
}

/// Lowers a condition program of a parent without effect-program bindings
/// (static abilities, restrictions, family envelopes, `unless`).
pub(in crate::oracle::canonical) fn lower_condition(condition: &ConditionNode) -> Value {
    lower_condition_node(condition, None)
        .unwrap_or_else(|reason| json!({ "kind": "unsupportedCondition", "reason": reason }))
}

/// Lowers a condition program at an effect-program position, resolving
/// referenced objects to the declarations or bound results its symbolic
/// bindings name.
pub(in crate::oracle::canonical) fn lower_sentence_condition(
    cursor: &mut OracleTokenCursor<'_>,
    condition: &ConditionNode,
    bindings: &ConditionObjectBindings<'_>,
) -> MachineResult<Value> {
    lower_condition_node(condition, Some(bindings)).map_err(|reason| {
        cursor.enter("lower.condition");
        cursor.fail(reason)
    })
}

type Lowered = Result<Value, &'static str>;

fn lower_condition_node(
    condition: &ConditionNode,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    Ok(match condition {
        BooleanConditionNode::Atom(atom) => lower_condition_atom(atom, bindings)?,
        BooleanConditionNode::And(operands) => and(operands
            .iter()
            .map(|operand| lower_condition_node(operand, bindings))
            .collect::<Result<Vec<_>, _>>()?),
        BooleanConditionNode::Or(operands) => or(operands
            .iter()
            .map(|operand| lower_condition_node(operand, bindings))
            .collect::<Result<Vec<_>, _>>()?),
        BooleanConditionNode::Not(operand) => negation(lower_condition_node(operand, bindings)?),
    })
}

fn lower_condition_atom(
    atom: &ConditionAtom,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    match atom {
        ConditionAtom::Compare(comparison) => lower_comparison(comparison, bindings),
        ConditionAtom::ObjectSatisfies(node) => lower_object_condition(node, bindings),
        ConditionAtom::EventHistory(node) => Ok(lower_event_history(node)),
        ConditionAtom::CastFact(node) => lower_cast_fact(node, bindings),
        ConditionAtom::ActionOutcome(ActionOutcomeNode::PreviousActionImpossible) => {
            let binding = bindings
                .and_then(|bindings| bindings.previous_action_result.clone())
                .ok_or("a previous instruction whose action records whether it was performed")?;
            Ok(not(
                json!({ "kind": "bindingNotEmpty", "binding": binding }),
            ))
        }
        // Resolved by the program lowering (`resolve_optional_outcomes`).
        ConditionAtom::ActionOutcome(ActionOutcomeNode::OptionalInstruction { performed }) => {
            bindings.ok_or("an effect program whose optional instruction the outcome reads")?;
            Ok(json!({ "kind": OPTIONAL_OUTCOME_CONDITION, "performed": performed }))
        }
        // Resolved by the program lowering (`resolve_optional_outcomes`).
        ConditionAtom::ActionOutcome(ActionOutcomeNode::RestatedDeclinedInstruction) => {
            bindings
                .ok_or("an effect program whose guarded optional instruction the outcome reads")?;
            Ok(json!({
                "kind": OPTIONAL_OUTCOME_CONDITION,
                "performed": false,
                "restated": true,
            }))
        }
        // Resolved by the program lowering (`resolve_performed_actions`).
        ConditionAtom::ActionOutcome(ActionOutcomeNode::Performed(node)) => {
            bindings.ok_or("an effect program whose earlier instruction the outcome reads")?;
            Ok(lower_pending_performed_action(node))
        }
        ConditionAtom::ActionOutcome(ActionOutcomeNode::CostNotPaid { payment }) => {
            Ok(not(json!({
                "kind": "costWasPaid",
                "decisionId": lower_choice_binding(*payment),
            })))
        }
        ConditionAtom::TurnOwnership(proposition) => Ok(if proposition.is_controller_turn {
            json!({ "kind": "duringControllerTurn", "player": controller() })
        } else {
            json!({ "kind": "notYourTurn" })
        }),
        ConditionAtom::PlayerTurn(node) => lower_player_turn(node),
        ConditionAtom::PlayerDesignation(node) => lower_player_designation(node),
        ConditionAtom::ObjectZone(node) => lower_object_zone(node, bindings),
        ConditionAtom::ObjectControl(node) => lower_object_control(node, bindings),
        ConditionAtom::CastChoice(node) => lower_cast_choice(node),
        ConditionAtom::SpellCastOrdinal(node) => lower_spell_cast_ordinal(node),
        ConditionAtom::TopCard(node) => lower_top_card(node),
        ConditionAtom::MostCommonColor(node) => lower_most_common_color(node),
        ConditionAtom::GameState(node) => Ok(lower_game_state_condition(node)),
    }
}

/// `castChoiceMade { spell: self, choice, mode?, manaCost? }`: a choice made
/// for the ability's own source as it was cast (CR 601.2b-f), read on the
/// resolving spell's decisions or on the record of the permanent it became.
fn lower_cast_choice(node: &CastChoiceNode) -> Lowered {
    let mut atom = json!({ "kind": "castChoiceMade", "spell": self_ref() });
    match &node.choice {
        CastChoice::GiftPromised => atom["choice"] = json!("gift"),
        CastChoice::Teamwork => atom["choice"] = json!("teamwork"),
        CastChoice::Escaped => atom["choice"] = json!("escape"),
        CastChoice::AlternativeMode(mode) => {
            atom["choice"] = json!("alternativeCost");
            atom["mode"] = json!(mode.ir_name());
        }
        CastChoice::AlternativeManaCost(cost) => {
            atom["choice"] = json!("alternativeCost");
            atom["manaCost"] = json!(cost);
        }
        // Each fact is its own cast-time record (CR 601.2i): the revealed
        // card of the optional reveal cost, or a controller comparison
        // evaluated as the spell became cast.
        CastChoice::AsCast(facts) => {
            let facts = facts
                .iter()
                .map(|fact| {
                    let mut fact_atom = atom.clone();
                    match fact {
                        CastTimeFact::Revealed(predicate) => {
                            fact_atom["choice"] = json!("revealedCard");
                            fact_atom["where"] = lower_card_object_predicate(predicate);
                        }
                        CastTimeFact::State(comparison) => {
                            fact_atom["choice"] = json!("stateAsCast");
                            fact_atom["condition"] = lower_comparison(comparison, None)?;
                        }
                    }
                    Ok(fact_atom)
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            atom = match <[Value; 1]>::try_from(facts) {
                Ok([fact]) => fact,
                Err(facts) => or(facts),
            };
        }
        // The announcement of the spell's optional additional cost is a
        // decision of another rule of the face (its casting declaration):
        // card composition binds this reader to that unique cost, or
        // rejects the ability (`contextual_binding.rs`).
        CastChoice::AdditionalCostPaid { beheld } => {
            atom =
                json!({ "kind": crate::oracle::contextual_binding::ADDITIONAL_COST_PAID_READER });
            if let Some(predicate) = beheld {
                atom["beheld"] = lower_card_object_predicate(predicate);
            }
        }
    }
    Ok(if node.negated { not(atom) } else { atom })
}

/// `spellCastOrdinal { spell, ordinal, where?, period? }`: the spell is its
/// caster's ORDINAL spell of the query this turn (or, with `period: game`,
/// this game; CR 601.2i), counted up to its own cast record. The spell is
/// the one a cast event observed (`triggeringSpell`) or the ability's own
/// source (`self`): the resolving spell, the permanent it became, or the
/// spell being cast, whose position is the next one.
fn lower_spell_cast_ordinal(node: &SpellCastOrdinalNode) -> Lowered {
    let spell = match node.spell {
        CastSpellReference::EventSpell => json!({ "kind": "triggeringSpell" }),
        CastSpellReference::Source(LocalObjectReference::SourceSelf) => self_ref(),
        _ => return Err("the spell a cast event observed or the ability's own source"),
    };
    let mut atom = json!({
        "kind": "spellCastOrdinal",
        "spell": spell,
        "ordinal": node.ordinal,
    });
    if node.period == CastHistoryPeriod::Game {
        atom["period"] = json!("game");
    }
    if let Some(predicate) = &node.predicate {
        atom["where"] = lower_spell_object_predicate(predicate)
            .ok_or("a spell predicate the cast record can evaluate")?;
    }
    Ok(atom)
}

/// `topCardMatches { player, zone, where }` (CR 401.1, 404.1).
fn lower_top_card(node: &TopCardConditionNode) -> Lowered {
    if node.player != ConditionPlayerSubject::Controller {
        return Err("the top card of the ability controller's own zone");
    }
    let filter = lower_card_object_predicate(&node.predicate);
    if filter.is_null() {
        return Err("a card characteristic that lowers to a nonempty filter");
    }
    Ok(json!({
        "kind": "topCardMatches",
        "player": controller(),
        "zone": node.zone.ir_name(),
        "where": filter,
    }))
}

/// `colorIsMostCommon { color, where, tieAllowed }` (CR 105.1): the color's
/// count among the permanents of `where` is at least every other color's
/// (strictly greater without `tieAllowed`).
fn lower_most_common_color(node: &MostCommonColorNode) -> Lowered {
    Ok(json!({
        "kind": "colorIsMostCommon",
        "color": canonical_color_name(node.color),
        "where": lower_permanent_object_predicate(&node.predicate),
        "tieAllowed": node.tie_allowed,
    }))
}

/// `you [didn't] control[led] OBJECT`: the shared player equality of the
/// object's controller (its last known controller once it left the
/// battlefield, CR 608.2h) and the ability's controller. Only an effect
/// program's resolution binds the object.
fn lower_object_control(
    node: &ObjectControlConditionNode,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    let bindings = bindings.ok_or("an object binding of an effect program")?;
    let ConditionObjectReference::Permanent(reference) = node.object else {
        return Err("a permanent whose controller the runtime reads");
    };
    let object = bound_permanent_reference_value(reference, bindings.permanent_targets)
        .ok_or("the previously declared permanent target slot in this lexical scope")?;
    let fact = json!({
        "kind": "playersEqual",
        "left": { "kind": "controllerOf", "object": object },
        "right": controller(),
    });
    Ok(if node.negated { not(fact) } else { fact })
}

/// `it's [not] their turn`: whether the active player is the player the
/// triggering event records (CR 500.1). `an opponent's turn` is the turn of
/// a player other than the controller, the negated controller turn.
fn lower_player_turn(node: &PlayerTurnNode) -> Lowered {
    let fact = match node.player {
        ConditionPlayerSubject::EventPlayer => json!({
            "kind": "isPlayersTurn",
            "player": { "kind": "triggeringPlayer" },
        }),
        ConditionPlayerSubject::Quantified {
            quantifier: PlayerQuantifier::Some,
            population: PlayerPopulation::Opponents,
        } => negation(json!({ "kind": "duringControllerTurn", "player": controller() })),
        _ => return Err("the turn of the controller, of an opponent or of the event's player"),
    };
    Ok(if node.is_turn { fact } else { negation(fact) })
}

/// A player designation for its holder: the controller, the player the
/// triggering event records, or each member of a quantified population
/// (`playerQuantifier` over `quantifiedPlayer`, CR 102.2-102.3).
fn lower_player_designation(node: &PlayerDesignationNode) -> Lowered {
    let held = |player: Value| -> Lowered {
        let atom = match &node.designation {
            PlayerDesignation::EnduringStory => {
                json!({ "kind": "hasEnduringStory", "player": player })
            }
            PlayerDesignation::CityBlessing => {
                json!({ "kind": "hasCityBlessing", "player": player })
            }
            PlayerDesignation::CompletedDungeon { dungeon } => {
                let mut atom = json!({ "kind": "completedDungeon", "player": player });
                if let Some(dungeon) = dungeon {
                    atom["name"] = json!(dungeon);
                }
                atom
            }
            PlayerDesignation::Monarch => json!({ "kind": "playerIsMonarch", "player": player }),
            PlayerDesignation::StartingPlayer => {
                json!({ "kind": "playerWasStartingPlayer", "player": player })
            }
            PlayerDesignation::Initiative => {
                json!({ "kind": "playerHasInitiative", "player": player })
            }
        };
        Ok(if node.held { atom } else { not(atom) })
    };
    if !node.designation.is_per_player() && node.subject != ConditionPlayerSubject::Controller {
        return Err("a designation the runtime records for the ability's controller");
    }
    match node.subject {
        ConditionPlayerSubject::Controller => held(controller()),
        ConditionPlayerSubject::EventPlayer => held(json!({ "kind": "triggeringPlayer" })),
        ConditionPlayerSubject::Quantified {
            quantifier,
            population,
        } => {
            let players = match population {
                PlayerPopulation::Opponents => {
                    json!({ "kind": "opponentsOf", "player": controller() })
                }
                PlayerPopulation::Players => json!({ "kind": "eachPlayer" }),
            };
            let inner = held(json!({ "kind": "quantifiedPlayer" }))?;
            let quantified = |quantifier: &str| {
                json!({
                    "kind": "playerQuantifier",
                    "quantifier": quantifier,
                    "players": players,
                    "condition": inner,
                })
            };
            Ok(match quantifier {
                PlayerQuantifier::Some => quantified("some"),
                PlayerQuantifier::Every => quantified("every"),
                PlayerQuantifier::None => not(quantified("some")),
            })
        }
        ConditionPlayerSubject::DefendingPlayer
        | ConditionPlayerSubject::AttackingPlayer
        | ConditionPlayerSubject::OpponentsTogether
        | ConditionPlayerSubject::ObjectController(_) => {
            Err("a designation holder the condition lowering binds")
        }
    }
}

/// `OBJECT is [not] in ZONE [or ZONE]` (CR 400.1). The source on the
/// battlefield is the continuous evaluator's `sourceOnBattlefield`; any
/// other object or zone is the generic `objectInZone` over the referenced
/// object, resolved like every object condition subject.
fn lower_object_zone(
    node: &ObjectZoneConditionNode,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    let fact = if node.object == ConditionObjectReference::SOURCE
        && node.zones == [ConditionZone::Battlefield]
    {
        json!({ "kind": "sourceOnBattlefield" })
    } else {
        let object = match (node.object, bindings) {
            (object, _) if object == ConditionObjectReference::SOURCE => self_ref(),
            (ConditionObjectReference::Permanent(reference), Some(bindings)) => {
                bound_permanent_reference_value(reference, bindings.permanent_targets)
                    .ok_or("the previously declared permanent target slot in this lexical scope")?
            }
            (ConditionObjectReference::CardTarget(binding), Some(bindings)) => bindings
                .card_targets
                .iter()
                .find_map(|(candidate, id)| (*candidate == binding).then(|| chosen_target(id)))
                .ok_or("the singular card target declared earlier in this sequence")?,
            (ConditionObjectReference::CardFocus, Some(bindings)) => bindings
                .card_focus
                .clone()
                .ok_or("a singular card result in the current card-collection scope")?,
            _ => return Err("an object whose current zone the runtime can read"),
        };
        json!({
            "kind": "objectInZone",
            "object": object,
            "zones": node.zones.iter().map(|zone| zone.ir_name()).collect::<Vec<_>>(),
        })
    };
    Ok(if node.negated { not(fact) } else { fact })
}

/// A cast fact of the ability's own source, the mana spent to cast the
/// spell a cast event observed, or the cast record of a permanent a
/// triggering event observed.
fn lower_cast_fact(node: &CastFactNode, bindings: Option<&ConditionObjectBindings<'_>>) -> Lowered {
    if let CastSpellReference::ObservedPermanent {
        object,
        by_controller,
    } = node.spell
    {
        return lower_observed_permanent_cast_record(node.fact, object, by_controller, bindings);
    }
    if let CastFact::ManaSpent { amount, negated } = node.fact {
        let spell = match node.spell {
            CastSpellReference::Source(_) => self_ref(),
            CastSpellReference::EventSpell => json!({ "kind": "triggeringSpell" }),
            CastSpellReference::DeclaredTarget(binding) => bindings
                .and_then(|bindings| {
                    bound_permanent_reference_value(
                        PermanentEffectReference::Target(binding),
                        bindings.permanent_targets,
                    )
                })
                .filter(|reference| reference["kind"] == "chosenTarget")
                .ok_or("the singular target declared earlier in this program")?,
            CastSpellReference::ObservedPermanent { .. } => {
                unreachable!("an observed permanent's record was lowered above")
            }
        };
        let spent = |symbol: Option<&str>| {
            let mut amount = json!({ "kind": "manaSpentToCast", "spell": spell.clone() });
            if let Some(symbol) = symbol {
                amount["symbol"] = json!(symbol);
            }
            amount
        };
        let fact = match amount {
            ManaSpentAmount::Symbols(counts) => {
                let mut atoms = ManaSpentAmount::SYMBOLS
                    .iter()
                    .zip(counts)
                    .filter(|(_, count)| *count > 0)
                    .map(|(symbol, count)| {
                        compare(">=", spent(Some(*symbol)), integer(i64::from(count)))
                    })
                    .collect::<Vec<_>>();
                match atoms.len() {
                    0 => return Err("at least one spent mana symbol"),
                    1 => atoms.remove(0),
                    _ => and(atoms),
                }
            }
            ManaSpentAmount::Total { operator, value } => {
                compare(operator.ir_operator(), spent(None), integer(value))
            }
            ManaSpentAmount::ProducedBy(subtype) => {
                let mut amount = spent(None);
                amount["producedBySubtype"] = json!(subtype);
                compare(">=", amount, integer(1))
            }
            // One of the five colors reached the bound (colorless is not a
            // color, CR 105.1).
            ManaSpentAmount::SameColor(count) => or(ManaSpentAmount::SYMBOLS[..5]
                .iter()
                .map(|symbol| compare(">=", spent(Some(*symbol)), integer(i64::from(count))))
                .collect()),
            // The five colors summed (colorless is not a color, CR 105.1).
            ManaSpentAmount::Colored { operator, value } => {
                let colored = ManaSpentAmount::SYMBOLS[..5]
                    .iter()
                    .map(|symbol| spent(Some(*symbol)))
                    .reduce(|left, right| json!({ "kind": "add", "left": left, "right": right }))
                    .expect("five colors");
                compare(operator.ir_operator(), colored, integer(value))
            }
        };
        return Ok(if negated { not(fact) } else { fact });
    }
    if node.spell != CastSpellReference::Source(LocalObjectReference::SourceSelf) {
        return Err("a cast fact of the ability's own source");
    }
    Ok(match node.fact {
        CastFact::ManaSpent { .. } => unreachable!("the mana spent was lowered above"),
        CastFact::Kicked => json!({ "kind": "wasKicked", "spell": self_ref() }),
        CastFact::CastDuringMainPhase => {
            json!({ "kind": "wasCastDuringMainPhase", "object": self_ref() })
        }
        CastFact::Cast { zone, negated } => {
            let fact = match zone {
                None => json!({ "kind": "wasCast", "object": self_ref() }),
                Some(SourceCastZone::Hand) => {
                    json!({ "kind": "wasCastFromHand", "object": self_ref() })
                }
                Some(SourceCastZone::Graveyard) => json!({
                    "kind": "wasCastFromZone", "object": self_ref(), "zone": "graveyard",
                }),
                Some(SourceCastZone::Exile) => json!({
                    "kind": "wasCastFromZone", "object": self_ref(), "zone": "exile",
                }),
            };
            if negated { not(fact) } else { fact }
        }
    })
}

/// The cast record a permanent the triggering event observed keeps (CR
/// 601.2a): `objectWasCast { object, fromHand? }`, read on that permanent
/// at trigger time and again on resolution (CR 603.4). `you cast it` names
/// the caster the record keeps (`caster`, CR 601.2a): the player who cast
/// the spell, whoever controls the permanent now (a control change after
/// it entered does not change who cast it). With a hand origin, `negated` is the
/// complement origin `from anywhere other than your hand`: cast, but not
/// from a hand; without one it negates the whole record.
fn lower_observed_permanent_cast_record(
    fact: CastFact,
    object: PermanentEffectReference,
    by_controller: bool,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    let CastFact::Cast { zone, negated } = fact else {
        return Err("whether the permanent the event observed was cast, and from a hand");
    };
    let object = bound_permanent_reference_value(
        object,
        bindings.map_or(&[][..], |bindings| bindings.permanent_targets),
    )
    .ok_or("the permanent the triggering event observed")?;
    let cast = |from_hand: bool| {
        let mut atom = json!({ "kind": "objectWasCast", "object": object.clone() });
        if from_hand {
            atom["fromHand"] = json!(true);
        }
        if by_controller {
            atom["caster"] = controller();
        }
        atom
    };
    let atoms = match zone {
        None => vec![cast(false)],
        Some(SourceCastZone::Hand) if negated => vec![cast(false), not(cast(true))],
        Some(SourceCastZone::Hand) => vec![cast(true)],
        Some(SourceCastZone::Graveyard | SourceCastZone::Exile) => {
            return Err("`from your hand`; a permanent does not remember another cast zone");
        }
    };
    let record = match <[Value; 1]>::try_from(atoms) {
        Ok([atom]) => atom,
        Err(atoms) => and(atoms),
    };
    Ok(if negated && zone.is_none() {
        not(record)
    } else {
        record
    })
}

/// `Compare(left, op, right)` for its player subject. A quantified subject
/// wraps the same comparison in `playerQuantifier`, whose inner condition
/// names the member with `quantifiedPlayer` (CR 102.2-102.3).
fn lower_comparison(
    comparison: &ConditionComparison,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    let lower_condition_number =
        |number: &ConditionNumber, player: Value| lower_condition_number(number, player, bindings);
    let operator = comparison.operator.ir_operator();
    match comparison.subject {
        ConditionPlayerSubject::Controller => Ok(compare(
            operator,
            lower_condition_number(&comparison.left, controller())?,
            lower_condition_number(&comparison.right, controller())?,
        )),
        // `that player ...`: the player the triggering event records.
        ConditionPlayerSubject::EventPlayer => {
            let player = || json!({ "kind": "triggeringPlayer" });
            Ok(compare(
                operator,
                lower_condition_number(&comparison.left, player())?,
                lower_condition_number(&comparison.right, player())?,
            ))
        }
        // `its controller ...`: the controller of the resolved object.
        ConditionPlayerSubject::ObjectController(reference) => {
            let player = object_controller(reference, bindings)?;
            Ok(compare(
                operator,
                lower_condition_number(&comparison.left, player.clone())?,
                lower_condition_number(&comparison.right, player)?,
            ))
        }
        // `defending player ...` in a static combat restriction: the
        // defending player the runtime binds for each combat check.
        ConditionPlayerSubject::DefendingPlayer => {
            let player = || json!({ "kind": "defendingPlayer" });
            Ok(compare(
                operator,
                lower_condition_number(&comparison.left, player())?,
                lower_condition_number(&comparison.right, player())?,
            ))
        }
        // `attacking player` in a static block restriction: the active
        // player, who attacks in that turn's combat (CR 506.2).
        ConditionPlayerSubject::AttackingPlayer => {
            let player = || json!({ "kind": "activePlayer" });
            Ok(compare(
                operator,
                lower_condition_number(&comparison.left, player())?,
                lower_condition_number(&comparison.right, player())?,
            ))
        }
        ConditionPlayerSubject::OpponentsTogether => {
            // `your opponents control N QUERY`: one count over every opponent.
            let (
                ConditionNumber::Player(PlayerStateMeasure::ControlledPermanents {
                    predicate, ..
                }),
                ConditionNumber::Integer(value),
            ) = (&comparison.left, &comparison.right)
            else {
                return Err("a controlled-permanent count of the opponents together");
            };
            Ok(compare(
                operator,
                json!({
                    "kind": "countPermanentsControlledByOpponents",
                    "player": controller(),
                    "where": lower_permanent_object_predicate(predicate),
                }),
                integer(*value),
            ))
        }
        ConditionPlayerSubject::Quantified {
            quantifier,
            population,
        } => {
            let players = match population {
                PlayerPopulation::Opponents => {
                    json!({ "kind": "opponentsOf", "player": controller() })
                }
                PlayerPopulation::Players => json!({ "kind": "eachPlayer" }),
            };
            let member = || json!({ "kind": "quantifiedPlayer" });
            let inner = compare(
                operator,
                lower_condition_number(&comparison.left, member())?,
                lower_condition_number(&comparison.right, member())?,
            );
            let quantified = |quantifier: &str| {
                json!({
                    "kind": "playerQuantifier",
                    "quantifier": quantifier,
                    "players": players,
                    "condition": inner,
                })
            };
            Ok(match quantifier {
                PlayerQuantifier::Some => quantified("some"),
                PlayerQuantifier::Every => quantified("every"),
                // `no opponent ...` is the negation of `an opponent ...`.
                PlayerQuantifier::None => not(quantified("some")),
            })
        }
    }
}

/// The controller of one object a condition names (CR 108.4): the permanent
/// the source is attached to, or the object's own reference (the source, a
/// declared target the program bound, the event's object, an action
/// result), which the runtime reads live and else as last known
/// information. A target without its declaration in scope has no value.
fn object_controller(
    reference: PermanentEffectReference,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    if let PermanentEffectReference::Attached(_) = reference {
        return Ok(json!({
            "kind": "controllerOfAttachedPermanent",
            "attachment": self_ref(),
        }));
    }
    let targets = bindings.map_or(&[][..], |bindings| bindings.permanent_targets);
    let object = bound_permanent_reference_value(reference, targets)
        .ok_or("the previously declared object whose controller the condition reads")?;
    Ok(json!({ "kind": "controllerOf", "object": object }))
}

fn lower_condition_number(
    number: &ConditionNumber,
    player: Value,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    match number {
        ConditionNumber::Integer(value) => Ok(integer(*value)),
        // A target property (`that creature's power`) reads the permanent
        // target the program declared before the condition (CR 608.2c).
        ConditionNumber::Expression(expression) => lower_numeric_expression(expression)
            .or_else(|| {
                let targets = bindings?.permanent_targets;
                let resolve = |binding: TargetBinding| {
                    targets
                        .iter()
                        .find(|(declared, _)| *declared == binding)
                        .map(|(_, id)| json!({ "kind": "chosenTarget", "id": id }))
                };
                lower_numeric_expression_with_bound_targets(expression, &resolve)
            })
            .ok_or("a numeric expression without a target binding"),
        // Bound by the program lowering to the action before the condition.
        ConditionNumber::ActionResultObjects(reference) => match reference.sharing {
            None => lower_action_result_objects(reference),
            Some(characteristic) => lower_action_result_sharing_group(reference, characteristic),
        },
        // The tokens an earlier creation of the program created, bound by
        // the program lowering (`bind_created_token_readers`); a creation
        // that was not performed bound nothing and created no token.
        ConditionNumber::CreatedTokens => Ok(json!({
            "kind": "countBoundObjects",
            "binding": super::CREATED_TOKENS_BINDING,
            "absentIsZero": true,
        })),
        ConditionNumber::Player(measure) => Ok(lower_player_measure(measure, player)),
        ConditionNumber::ControllerMeasure(measure) => {
            Ok(lower_player_measure(measure, controller()))
        }
        ConditionNumber::GreatestOpponent(PlayerStateMeasure::ControlledPermanents {
            predicate,
            ..
        }) => Ok(json!({
            "kind": "greatestOpponentPermanentCount",
            "player": player,
            "where": lower_permanent_object_predicate(predicate),
        })),
        // CR 102.2-102.3: the extreme value of one measure over the
        // opponents of `player`, each opponent read as the measure's player.
        ConditionNumber::GreatestOpponent(measure) => Ok(json!({
            "kind": "opponentExtremum",
            "extremum": "greatest",
            "player": player,
            "value": lower_player_measure(measure, json!({ "kind": "quantifiedPlayer" })),
        })),
        ConditionNumber::LeastOpponent(measure) => Ok(json!({
            "kind": "opponentExtremum",
            "extremum": "least",
            "player": player,
            "value": lower_player_measure(measure, json!({ "kind": "quantifiedPlayer" })),
        })),
    }
}

/// The recorded event kind(s) of a history pattern.
fn history_event_kind(event: HistoryEvent) -> Value {
    let kind = match event {
        HistoryEvent::SpellCast => "spellCast",
        HistoryEvent::CardDrawn => "cardDrawn",
        HistoryEvent::LifeGained => "lifeGained",
        HistoryEvent::LifeLost => "lifeLost",
        HistoryEvent::LifeChanged => return json!(["lifeGained", "lifeLost"]),
        HistoryEvent::DamageDealtToPlayer | HistoryEvent::DamageDealtToPermanent => "damageDealt",
        HistoryEvent::AttackerDeclared => "attackerDeclared",
        HistoryEvent::PermanentDied => "permanentDied",
        HistoryEvent::PermanentLeftBattlefield => "permanentLeftBattlefield",
        HistoryEvent::PermanentEntered => "permanentEnteredBattlefield",
        HistoryEvent::LibrarySearched => "librarySearched",
        HistoryEvent::PermanentSacrificed => "permanentSacrificed",
        HistoryEvent::CardDiscarded => "cardDiscarded",
        HistoryEvent::CardCycled => "cardCycled",
        HistoryEvent::TokenCreated => "tokenCreated",
        HistoryEvent::CountersPlaced => "countersPlaced",
        HistoryEvent::LandPlayed => "landPlayed",
        HistoryEvent::CardsPutIntoGraveyard => "cardsEnteredGraveyard",
        HistoryEvent::CombatPhaseStarted => "combatPhaseStarted",
        HistoryEvent::CrimeCommitted => "crimeCommitted",
        HistoryEvent::CardLeftGraveyard => "cardLeftGraveyard",
        HistoryEvent::CardPutIntoExile => "cardEnteredExile",
        HistoryEvent::SpellCountered => "spellCountered",
    };
    json!(kind)
}

/// The player relation of a history player, relative to the controller.
fn history_player_relation(player: HistoryPlayer, event: HistoryEvent) -> Option<Value> {
    match player {
        // Damage to a player: an event of any player, never of a creature.
        HistoryPlayer::Any if event == HistoryEvent::DamageDealtToPlayer => {
            Some(json!({ "kind": "eachPlayer" }))
        }
        HistoryPlayer::Any => None,
        HistoryPlayer::Controller => Some(controller()),
        HistoryPlayer::Opponent => Some(json!({ "kind": "opponentsOf", "player": controller() })),
    }
}

/// `EventHistory(Pattern, scope)` as the generic event count of the engine
/// (`countEventsThisTurn` / `countEventsPreviousTurn`) compared with its
/// threshold. The controller's life this turn is the shared numeric fact of
/// that player (`lifeGainedThisTurn`, `lifeLostThisTurn`).
fn lower_event_history(node: &EventHistoryNode) -> Value {
    let pattern = &node.pattern;
    let operator = node.operator.ir_operator();
    if pattern.player == HistoryPlayer::Controller
        && pattern.object.is_none()
        && pattern.measure == HistoryMeasure::Amount
        && node.scope == HistoryScope::ThisTurn
        && node.aggregate == HistoryAggregate::Total
        && pattern.qualifiers == HistoryQualifiers::default()
    {
        let fact = match pattern.event {
            HistoryEvent::LifeGained => Some("lifeGainedThisTurn"),
            HistoryEvent::LifeLost => Some("lifeLostThisTurn"),
            _ => None,
        };
        if let Some(fact) = fact {
            return compare(
                operator,
                json!({ "kind": fact, "player": controller() }),
                integer(node.threshold),
            );
        }
    }
    compare(
        operator,
        lower_event_history_count(pattern, node.scope, node.aggregate),
        integer(node.threshold),
    )
}

/// The engine's generic event count (`countEventsThisTurn` /
/// `countEventsPreviousTurn`) of one history pattern. A comparison atom and
/// a counted numeric expression (`for each spell you've cast this turn`)
/// share it.
pub(in crate::oracle::canonical) fn lower_event_history_count(
    pattern: &EventHistoryPattern,
    scope: HistoryScope,
    aggregate: HistoryAggregate,
) -> Value {
    let mut count = json!({
        "kind": match scope {
            HistoryScope::ThisTurn | HistoryScope::ThisCombat => "countEventsThisTurn",
            HistoryScope::LastTurn => "countEventsPreviousTurn",
            // Every record of the game (CR 103.8: the game's records start
            // with its first turn).
            HistoryScope::ThisGame => "countEvents",
        },
        "event": history_event_kind(pattern.event),
    });
    let qualifiers = &pattern.qualifiers;
    let player = history_player_relation(pattern.player, pattern.event);
    if pattern.event == HistoryEvent::CountersPlaced {
        // The placement's player is the permanent's controller; the actor
        // is the recorded placer.
        if let Some(actor) = player {
            count["relatedPlayers"] = json!({ "placedByPlayerId": actor });
        }
        if let Some(recipient) = qualifiers
            .recipient_controller
            .and_then(|recipient| history_player_relation(recipient, pattern.event))
        {
            count["player"] = recipient;
        }
    } else if pattern.event == HistoryEvent::SpellCountered {
        // The countered spell's recorded caster (CR 601.2a), not its
        // controller as it was countered; the countering object's
        // controller is a second related player.
        let mut related = serde_json::Map::new();
        if let Some(caster) = player {
            related.insert("casterId".to_string(), caster);
        }
        if let Some(counterer) = qualifiers
            .counterer_controller
            .and_then(|counterer| history_player_relation(counterer, pattern.event))
        {
            related.insert("counterSourceControllerId".to_string(), counterer);
        }
        if !related.is_empty() {
            count["relatedPlayers"] = Value::Object(related);
        }
    } else if let Some(player) = player {
        count["player"] = player;
    }
    if let Some(source_controller) = qualifiers
        .source_controller
        .and_then(|controller| history_player_relation(controller, pattern.event))
    {
        // The recorded controller of the damage source, not the damaged
        // player the pattern's own `player` reads.
        count["relatedPlayers"] = json!({ "sourceControllerId": source_controller });
    }
    if qualifiers.zone_owner {
        // CR 404.2: the departing card's owner, not its controller.
        count["relation"] = json!("owner");
    }
    let filter = pattern
        .object
        .as_ref()
        .map(|predicate| match pattern.event {
            HistoryEvent::SpellCast | HistoryEvent::SpellCountered => {
                lower_spell_object_predicate(predicate).unwrap_or(Value::Null)
            }
            HistoryEvent::CardDiscarded
            | HistoryEvent::CardCycled
            | HistoryEvent::CardDrawn
            | HistoryEvent::LandPlayed
            | HistoryEvent::CardsPutIntoGraveyard
            | HistoryEvent::CardLeftGraveyard
            | HistoryEvent::CardPutIntoExile => lower_card_object_predicate(predicate),
            _ => lower_permanent_object_predicate(predicate),
        });
    match scope {
        HistoryScope::ThisTurn | HistoryScope::ThisCombat => {
            count["where"] = filter.unwrap_or(Value::Null);
        }
        HistoryScope::LastTurn | HistoryScope::ThisGame => {
            if let Some(filter) = filter {
                count["where"] = filter;
            }
        }
    }
    if scope == HistoryScope::ThisCombat {
        // CR 506.1: the records since the current combat phase began.
        count["since"] = history_event_kind(HistoryEvent::CombatPhaseStarted);
    }
    if let Some(zone) = qualifiers.cast_zone {
        // CR 601.2a: the zone the spell-cast record keeps.
        count["fromZone"] = json!(match zone {
            SourceCastZone::Hand => "hand",
            SourceCastZone::Graveyard => "graveyard",
            SourceCastZone::Exile => "exile",
        });
    }
    let mut detail = serde_json::Map::new();
    if let Some(counter) = &qualifiers.counter {
        detail.insert("counter".to_string(), json!(counter.as_str()));
    }
    if let Some(HistoryDestination::Hand) = qualifiers.destination {
        detail.insert("destination".to_string(), json!("hand"));
    }
    if let Some(combat) = qualifiers.combat_damage {
        detail.insert("combat".to_string(), json!(combat));
    }
    if qualifiers.source_commander {
        // The damage record keeps whether its source was a commander.
        detail.insert("sourceIsCommander".to_string(), json!(true));
    }
    if let Some(HistoryCastMode::Warp) = qualifiers.cast_mode {
        // A JSON pointer into the cast record's decisions.
        detail.insert("/decisions/useWarp".to_string(), json!(true));
    }
    if !detail.is_empty() {
        count["detail"] = Value::Object(detail);
    }
    if qualifiers.exclude_source {
        count["excludeObject"] = json!({ "kind": "self" });
    }
    if qualifiers.object_is_source {
        // The event object is the ability's own source.
        count["object"] = json!({ "kind": "self" });
    }
    match pattern.measure {
        HistoryMeasure::Occurrences => {}
        HistoryMeasure::Amount => count["measure"] = json!("amount"),
        HistoryMeasure::Cards => count["measure"] = json!("cards"),
        HistoryMeasure::Count => count["measure"] = json!("count"),
        HistoryMeasure::Power => count["measure"] = json!("power"),
        HistoryMeasure::ManaValue => count["measure"] = json!("manaValue"),
    }
    if scope == HistoryScope::LastTurn || aggregate == HistoryAggregate::GreatestPerPlayer {
        count["aggregate"] = json!(match aggregate {
            HistoryAggregate::Total => "total",
            HistoryAggregate::GreatestPerPlayer => "greatestPerPlayer",
        });
    }
    count
}

/// An object condition. Without program bindings, the only object is the
/// ability's source; its tapped, combat, modified and designation states
/// lower to the continuous evaluator's source-state kinds.
fn lower_object_condition(
    node: &ReferencedObjectConditionNode,
    bindings: Option<&ConditionObjectBindings<'_>>,
) -> Lowered {
    // `this spell was bargained`, `it was foretold` (CR 702.166b,
    // 702.143d): a cast-record designation of the ability's own source is
    // the choice its cast record keeps, read on the resolving spell or on
    // the permanent it became.
    if node.object == ConditionObjectReference::SOURCE
        && let ObjectPredicate::Designation(designation) = &node.predicate
        && let Some(choice) = designation.cast_choice()
    {
        return Ok(json!({ "kind": "castChoiceMade", "spell": self_ref(), "choice": choice }));
    }
    // `if this card is suspended` (CR 702.62b): the source card in exile,
    // with suspend and a time counter, read where the trigger functions.
    if node.object == ConditionObjectReference::SOURCE
        && node.predicate == ObjectPredicate::Status(ObjectStatus::Suspended)
    {
        return Ok(json!({ "kind": "sourceIsSuspended" }));
    }
    let Some(bindings) = bindings else {
        if let ConditionObjectReference::Permanent(PermanentEffectReference::Attached(_)) =
            node.object
        {
            // The permanent the source is attached to (CR 301.5a, 303.4a).
            let filter = lower_permanent_object_predicate(&node.predicate);
            if filter.is_null() {
                return Err("a characteristic that lowers to a nonempty object filter");
            }
            return Ok(json!({
                "kind": "objectMatchesFilter",
                "object": { "kind": "attachedPermanent", "attachment": self_ref() },
                "where": filter,
            }));
        }
        if node.object != ConditionObjectReference::SOURCE {
            return Err("an object binding of an effect program");
        }
        let source = || json!({ "kind": "isTapped", "object": self_ref() });
        let state = match &node.predicate {
            ObjectPredicate::Status(ObjectStatus::Tapped) => Some(source()),
            ObjectPredicate::Status(ObjectStatus::Untapped) => Some(not(source())),
            ObjectPredicate::Status(ObjectStatus::Attacking) => {
                Some(json!({ "kind": "isAttacking", "object": self_ref() }))
            }
            ObjectPredicate::Status(ObjectStatus::Blocking) => {
                Some(json!({ "kind": "isBlocking", "object": self_ref() }))
            }
            ObjectPredicate::Status(ObjectStatus::Modified) => {
                Some(json!({ "kind": "sourceIsModified" }))
            }
            ObjectPredicate::Designation(designation) => Some(json!({
                "kind": "sourceFlagSet",
                "flag": designation.flag(),
            })),
            _ => None,
        };
        if let Some(state) = state {
            return Ok(state);
        }
        let filter = lower_permanent_object_predicate(&node.predicate);
        if filter.is_null() {
            return Err("a characteristic that lowers to a nonempty object filter");
        }
        return Ok(json!({ "kind": "objectMatchesFilter", "object": self_ref(), "where": filter }));
    };
    if let ConditionObjectReference::DepartedTarget(binding) = node.object {
        // CR 608.2h: the target's last known information. A numeric
        // property reads the target's captured values; a type-line
        // predicate reads its departure record (the current object wins
        // while it is still on the battlefield).
        let target = bound_permanent_reference_value(
            PermanentEffectReference::Target(binding),
            bindings.permanent_targets,
        )
        .ok_or("the previously declared permanent target slot in this lexical scope")?;
        if let ObjectPredicate::NumericComparison {
            left,
            operator,
            right,
        } = &node.predicate
        {
            let mut comparison = lower_selector_numeric_comparison(*left, *operator, right)
                .ok_or("a numeric bound the last-known comparison can evaluate")?;
            comparison["left"]["object"] = target;
            return Ok(comparison);
        }
        let filter = lower_permanent_object_predicate(&node.predicate);
        if filter.is_null() {
            return Err("a characteristic that lowers to a nonempty object filter");
        }
        return Ok(json!({
            "kind": "departedObjectMatches",
            "object": target,
            "where": filter,
        }));
    }
    let (object, filter) = match node.object {
        ConditionObjectReference::DepartedTarget(_) => {
            unreachable!("a departed target was lowered above")
        }
        // Each member of a distributive static subject: its static parent
        // composes the predicate with the affected objects instead.
        ConditionObjectReference::DistributedSubject => {
            return Err(
                "a per-object condition its distributive static parent composes with the affected objects",
            );
        }
        ConditionObjectReference::Permanent(reference) => (
            bound_permanent_reference_value(reference, bindings.permanent_targets)
                .ok_or("the previously declared permanent target slot in this lexical scope")?,
            match reference {
                // The card an earlier action moved is read as that card.
                PermanentEffectReference::ActionResult(result) if !result.permanent => {
                    lower_card_object_predicate(&node.predicate)
                }
                _ => lower_permanent_object_predicate(&node.predicate),
            },
        ),
        // The spell the triggering cast record binds, on the stack.
        ConditionObjectReference::EventSpell => (
            json!({ "kind": "triggeringStackObject" }),
            lower_spell_object_predicate(&node.predicate).unwrap_or(Value::Null),
        ),
        ConditionObjectReference::CardTarget(binding) => (
            bindings
                .card_targets
                .iter()
                .find_map(|(candidate, id)| (*candidate == binding).then(|| chosen_target(id)))
                .ok_or("the singular card target declared earlier in this sequence")?,
            lower_card_object_predicate(&node.predicate),
        ),
        ConditionObjectReference::CardFocus => (
            bindings
                .card_focus
                .clone()
                .ok_or("a singular card result in the current card-collection scope")?,
            lower_card_object_predicate(&node.predicate),
        ),
        // The object a cost paid with, recorded by its unique producing cost
        // (`contextual_binding.rs` proves and installs it, CR 608.2h).
        ConditionObjectReference::CostPaid(object) => (
            json!({ "kind": "decisionResult", "decisionId": object.decision_id() }),
            match object.domain() {
                ObjectKind::Card => lower_card_object_predicate(&node.predicate),
                _ => lower_permanent_object_predicate(&node.predicate),
            },
        ),
    };
    if filter.is_null() {
        return Err("a characteristic that lowers to a nonempty object filter");
    }
    Ok(json!({ "kind": "objectMatchesFilter", "object": object, "where": filter }))
}
