use super::super::*;

/// These are execution facts about the typed action, never a recursive search
/// through token definitions or granted abilities. Creating a Treasure does
/// not produce mana while this program resolves. New composite action nodes
/// must explicitly describe their execution semantics here.
pub(in crate::oracle::canonical) fn produces_mana_while_resolving(
    effect: &LocalEffectNode,
) -> bool {
    match effect {
        LocalEffectNode::OptionalSequence(body) => {
            body.effects.iter().any(produces_mana_while_resolving)
        }
        LocalEffectNode::CardAction(_) => false,
        LocalEffectNode::AddMana(_) => true,
        // `that player adds {G}`: the mana another player adds is still
        // mana this program adds while it resolves (CR 605.1a).
        LocalEffectNode::Performed(node) => produces_mana_while_resolving(&node.effect),
        LocalEffectNode::Retarget(_)
        | LocalEffectNode::CounterSpell(_)
        | LocalEffectNode::TemporaryKeywordGrant(_)
        | LocalEffectNode::DealDamage(_)
        | LocalEffectNode::DrawCards(_)
        | LocalEffectNode::OptionalDrawCards(_)
        | LocalEffectNode::MillCards(_)
        | LocalEffectNode::Amass(_)
        | LocalEffectNode::EmpowerJace(_)
        | LocalEffectNode::Investigate(_)
        | LocalEffectNode::ControllerKeywordAction(_)
        | LocalEffectNode::DiscardCards(_)
        | LocalEffectNode::Scry(_)
        | LocalEffectNode::Surveil(_)
        | LocalEffectNode::Earthbend(_)
        | LocalEffectNode::TransformPermanent(_)
        | LocalEffectNode::PutCounters(_)
        | LocalEffectNode::MoveCounters(_)
        | LocalEffectNode::MoveSource(_)
        | LocalEffectNode::MoveResultCard(_)
        | LocalEffectNode::MoveCards(_)
        | LocalEffectNode::ZoneBatch(_)
        | LocalEffectNode::ZoneChange(_)
        | LocalEffectNode::Airbend(_)
        | LocalEffectNode::TargetCardZoneChange(_)
        | LocalEffectNode::CreateExplicitTokens(_)
        | LocalEffectNode::CreateTokens(_)
        | LocalEffectNode::CreateNamedTokens(_)
        | LocalEffectNode::OptionalLibrarySearch(_)
        | LocalEffectNode::ControllerLibrarySearch(_)
        | LocalEffectNode::OptionalCardDeployment(_)
        | LocalEffectNode::GainLife(_)
        | LocalEffectNode::LoseLife(_)
        | LocalEffectNode::PlayerAction(_)
        | LocalEffectNode::TargetPlayerLife(_)
        | LocalEffectNode::LoseAbilities(_)
        | LocalEffectNode::DestroyReferencedSet(_)
        | LocalEffectNode::DestroyCollection(_)
        | LocalEffectNode::Sacrifice(_)
        | LocalEffectNode::ModifyStats(_)
        | LocalEffectNode::BecomeTypes(_)
        | LocalEffectNode::QuantifiedPlayerAction(_)
        | LocalEffectNode::TemporaryPlayerPermission(_)
        | LocalEffectNode::SelectedPermanents(_)
        | LocalEffectNode::TapPermanents(_)
        | LocalEffectNode::UntapRestriction(_)
        | LocalEffectNode::RuleChange(_)
        | LocalEffectNode::PermanentKeywordAction(_)
        | LocalEffectNode::ControlChange(_)
        | LocalEffectNode::CopyStackObject(_)
        | LocalEffectNode::AdditionalPhases(_)
        | LocalEffectNode::RepeatProcess(_)
        | LocalEffectNode::CastSpellEntryCounters(_)
        | LocalEffectNode::PreventDamage(_)
        | LocalEffectNode::Attach(_)
        | LocalEffectNode::Choose(_)
        | LocalEffectNode::ReferencedPermanentAction(_)
        | LocalEffectNode::UntapTarget(_)
        | LocalEffectNode::Fight(_) => false,
    }
}

/// CR605.1a (2026-11-06): current execution must not move cards to or
/// from a library. Granted/token abilities and reads of library size do not
/// execute here. Each action and each zone enum is matched exhaustively so
/// future grammar additions must explicitly describe this execution fact.
pub(in crate::oracle::canonical) fn moves_cards_to_or_from_library(
    effect: &LocalEffectNode,
) -> bool {
    match effect {
        LocalEffectNode::PlayerAction(node) => match &node.action {
            SingularPlayerAction::Draw(_)
            | SingularPlayerAction::Mill(_)
            | SingularPlayerAction::ShuffledPile { .. }
            | SingularPlayerAction::Scry(_) => true,
            SingularPlayerAction::Life(_)
            | SingularPlayerAction::Discard(_)
            | SingularPlayerAction::Sacrifice(_)
            | SingularPlayerAction::Venture(_)
            | SingularPlayerAction::Proliferate(_)
            | SingularPlayerAction::Counters(_)
            | SingularPlayerAction::Hand(_)
            | SingularPlayerAction::CreateTokens(_)
            | SingularPlayerAction::ExtraTurn(_)
            | SingularPlayerAction::Designation(_)
            | SingularPlayerAction::Skip(_)
            | SingularPlayerAction::Controlled(_)
            | SingularPlayerAction::Prohibition(_)
            | SingularPlayerAction::Status(_)
            | SingularPlayerAction::Resource(_)
            | SingularPlayerAction::SetLifeTotal(_)
            | SingularPlayerAction::Pay(_)
            | SingularPlayerAction::RuleObject(_)
            | SingularPlayerAction::ReferencedCards { .. } => false,
        },
        LocalEffectNode::OptionalSequence(body) => {
            body.effects.iter().any(moves_cards_to_or_from_library)
        }
        LocalEffectNode::CardAction(action) => match action {
            CardActionNode::Look { .. }
            | CardActionNode::LookAt(_)
            | CardActionNode::Reveal(_)
            | CardActionNode::RevealUntil { .. }
            | CardActionNode::Choose(_)
            | CardActionNode::ChooseFromZone(_)
            | CardActionNode::ChooseHidden(_)
            | CardActionNode::GrantKeyword(_)
            | CardActionNode::SuspendEventSpell { .. }
            | CardActionNode::PerpetualChange(_)
            | CardActionNode::PayOrPlaceEach(_)
            | CardActionNode::ChooseTargetCards(_)
            | CardActionNode::Copy { .. }
            | CardActionNode::Permit(_) => false,
            CardActionNode::Shuffle { .. } => true,
            CardActionNode::Move { destination, .. } => destination.zone != CardZoneName::Library,
        },
        LocalEffectNode::DrawCards(_)
        | LocalEffectNode::OptionalDrawCards(_)
        | LocalEffectNode::MillCards(_)
        | LocalEffectNode::Scry(_)
        | LocalEffectNode::Surveil(_) => true,
        LocalEffectNode::OptionalLibrarySearch(search)
        | LocalEffectNode::ControllerLibrarySearch(search) => match search.destination {
            SearchDestination::Zone(zone) => match zone {
                CardZoneName::Library => false,
                CardZoneName::Hand
                | CardZoneName::Graveyard
                | CardZoneName::Exile
                | CardZoneName::Battlefield => true,
            },
            SearchDestination::Battlefield { .. } => true,
            // This node selects from and returns to the same player's
            // library; ordering within a zone does not cross its boundary.
            SearchDestination::LibraryTop => false,
            // The selection only binds the found cards; the action that
            // later moves them is classified on its own.
            SearchDestination::Bound => false,
        },
        LocalEffectNode::MoveCards(movement) => {
            fn is_library(zone: LocalZone) -> bool {
                match zone {
                    LocalZone::Library => true,
                    LocalZone::Hand => false,
                }
            }
            // Both zones belong to movement.player. A future cross-player
            // library move needs separate source/destination identities.
            is_library(movement.source) != is_library(movement.destination)
        }
        LocalEffectNode::TargetCardZoneChange(movement) => {
            let source_is_library = match movement.source_zone {
                TargetCardSourceZone::AnyGraveyard
                | TargetCardSourceZone::SingleGraveyard
                | TargetCardSourceZone::ControllerGraveyard => false,
            };
            let destination_is_library = match movement.action {
                CardZoneChangeAction::Move(CardZoneDestination::TargetOwnerLibraryTop) => true,
                CardZoneChangeAction::Exile
                | CardZoneChangeAction::Move(CardZoneDestination::ControllerHand) => false,
            };
            source_is_library || destination_is_library
        }
        LocalEffectNode::MoveSource(movement)
        | LocalEffectNode::MoveResultCard(super::super::automata::MoveResultCardNode {
            movement,
            ..
        }) => match (movement.from, movement.to) {
            // The source moves itself; a positioned library placement is the
            // same boundary as the shuffled library zone and is not classified
            // as a cross-zone library boundary here.
            (
                SourceZone::Battlefield
                | SourceZone::Exile
                | SourceZone::Graveyard
                | SourceZone::Hand
                | SourceZone::Library
                | SourceZone::PositionedLibrary(_),
                SourceZone::Battlefield
                | SourceZone::Exile
                | SourceZone::Graveyard
                | SourceZone::Hand
                | SourceZone::Library
                | SourceZone::PositionedLibrary(_),
            ) => false,
        },
        LocalEffectNode::OptionalCardDeployment(deployment) => {
            let source_is_library = match deployment.source {
                CardDeploymentSourceZone::Hand | CardDeploymentSourceZone::Graveyard => false,
            };
            let destination_is_library = match deployment.destination {
                CardDeploymentDestination::Battlefield => false,
            };
            source_is_library || destination_is_library
        }
        LocalEffectNode::ZoneChange(movement) | LocalEffectNode::Airbend(movement) => {
            match movement.action {
                ZoneChangeAction::Exile | ZoneChangeAction::Destroy => false,
                ZoneChangeAction::Move(ZoneChangeDestination::OwnerHand) => false,
                ZoneChangeAction::Move(ZoneChangeDestination::OwnerLibrary(_)) => true,
            }
        }
        LocalEffectNode::ZoneBatch(movement) => match movement.collection {
            ZoneCollectionNode::AllGraveyards | ZoneCollectionNode::OpponentGraveyards => false,
        },
        LocalEffectNode::Retarget(_)
        | LocalEffectNode::CounterSpell(_)
        | LocalEffectNode::TemporaryKeywordGrant(_)
        | LocalEffectNode::AddMana(_)
        | LocalEffectNode::DiscardCards(_)
        | LocalEffectNode::DealDamage(_)
        | LocalEffectNode::Amass(_)
        | LocalEffectNode::EmpowerJace(_)
        | LocalEffectNode::Investigate(_)
        | LocalEffectNode::ControllerKeywordAction(_)
        | LocalEffectNode::Earthbend(_)
        | LocalEffectNode::TransformPermanent(_)
        | LocalEffectNode::PutCounters(_)
        | LocalEffectNode::MoveCounters(_)
        | LocalEffectNode::CreateExplicitTokens(_)
        | LocalEffectNode::CreateTokens(_)
        | LocalEffectNode::CreateNamedTokens(_)
        | LocalEffectNode::GainLife(_)
        | LocalEffectNode::LoseLife(_)
        | LocalEffectNode::TargetPlayerLife(_)
        | LocalEffectNode::LoseAbilities(_)
        | LocalEffectNode::DestroyReferencedSet(_)
        | LocalEffectNode::DestroyCollection(_)
        | LocalEffectNode::Sacrifice(_)
        | LocalEffectNode::ModifyStats(_)
        | LocalEffectNode::BecomeTypes(_)
        | LocalEffectNode::QuantifiedPlayerAction(_)
        | LocalEffectNode::TemporaryPlayerPermission(_)
        | LocalEffectNode::SelectedPermanents(_)
        | LocalEffectNode::TapPermanents(_)
        | LocalEffectNode::UntapRestriction(_)
        | LocalEffectNode::RuleChange(_)
        | LocalEffectNode::Performed(_)
        | LocalEffectNode::PermanentKeywordAction(_)
        | LocalEffectNode::ControlChange(_)
        | LocalEffectNode::CopyStackObject(_)
        | LocalEffectNode::AdditionalPhases(_)
        | LocalEffectNode::RepeatProcess(_)
        | LocalEffectNode::CastSpellEntryCounters(_)
        | LocalEffectNode::PreventDamage(_)
        | LocalEffectNode::Attach(_)
        | LocalEffectNode::Choose(_)
        | LocalEffectNode::ReferencedPermanentAction(_)
        | LocalEffectNode::UntapTarget(_)
        | LocalEffectNode::Fight(_) => false,
    }
}

fn costs_move_cards_to_or_from_library(costs: &ActivationCostSequenceNode) -> bool {
    costs.costs.iter().any(|cost| match cost {
        LocalActivationCostNode::PayMana(_)
        | LocalActivationCostNode::TapSelf(_)
        | LocalActivationCostNode::PayLife(_)
        | LocalActivationCostNode::PayPlayerCounters(_)
        | LocalActivationCostNode::SacrificeSelf(_)
        | LocalActivationCostNode::DiscardSelf(_)
        | LocalActivationCostNode::ExileSelf(_)
        | LocalActivationCostNode::DiscardCard(_)
        | LocalActivationCostNode::TapObjects(_)
        | LocalActivationCostNode::TapTotalPower(_)
        | LocalActivationCostNode::SacrificeObject(_)
        | LocalActivationCostNode::RemoveSourceCounters(_)
        | LocalActivationCostNode::RemoveControlledCounters(_)
        | LocalActivationCostNode::ExileCards(_)
        | LocalActivationCostNode::ReturnSelf
        | LocalActivationCostNode::ReturnObjects(_)
        | LocalActivationCostNode::ExilePermanents(_)
        | LocalActivationCostNode::PutSourceCounters(_)
        | LocalActivationCostNode::PutChosenCounters(_)
        | LocalActivationCostNode::RevealSelf
        | LocalActivationCostNode::RevealCards(_)
        | LocalActivationCostNode::ExertSelf
        | LocalActivationCostNode::UntapSelf
        | LocalActivationCostNode::ChosenX(_)
        | LocalActivationCostNode::Blight(_) => false,
        // A mill cost moves the payer's top library cards (CR 701.13a).
        LocalActivationCostNode::Mill { .. } => true,
        // Keyword-action costs move graveyard cards or permanents only.
        LocalActivationCostNode::KeywordAction(_) => false,
        // Cards put on top of or on the bottom of a library (CR 401.4).
        LocalActivationCostNode::PutCardsInLibrary(_)
        | LocalActivationCostNode::PutSourceInLibrary(_) => true,
        LocalActivationCostNode::Designated(designated) => {
            matches!(designated, DesignatedActivationCost::ExileLibraryTop { .. })
        }
    })
}

/// CR605 qualification facts supplied by typed producers, before IR lowering.
/// Cost choices are not targets of the ability. Producing mana need not be
/// its only action; backend sequencing capabilities are checked separately.
pub(in crate::oracle::canonical) struct ManaAbilityQualificationFacts {
    pub(in crate::oracle::canonical) could_add_mana: bool,
    pub(in crate::oracle::canonical) has_targets: bool,
    pub(in crate::oracle::canonical) is_loyalty: bool,
    pub(in crate::oracle::canonical) effects_cross_library: bool,
    pub(in crate::oracle::canonical) costs_cross_library: bool,
}

impl ManaAbilityQualificationFacts {
    pub(in crate::oracle::canonical) fn qualifies(&self) -> bool {
        self.could_add_mana
            && !self.has_targets
            && !self.is_loyalty
            && !self.effects_cross_library
            && !self.costs_cross_library
    }
}

/// Facts describe execution of this program, not abilities embedded in a
/// created token. One AddMana action can produce a fixed vector or offer a
/// choice; it is still one production action in either case.
pub(in crate::oracle::canonical) struct ManaProgramFacts {
    immediate_mana_actions: usize,
    first_action_produces_mana: bool,
    moves_library: bool,
    /// `Choose a color. Add ... of that color ...`: the choice is the color
    /// decision of the production that reads it (CR 106.1b, 608.2d).
    leading_color_choice: bool,
    /// Whether the lowering folded that choice into the production.
    color_choice_folded: bool,
    /// The program is exactly one production instruction: the shape the
    /// off-battlefield mana executor runs (`engine/actions`, one direct
    /// production, CR 605.3b).
    single_direct_production: bool,
}

/// Whether a production reads the color chosen on resolution.
fn production_reads_resolution_color(effect: &AddManaEffectNode) -> bool {
    match effect {
        AddManaEffectNode::Qualified { production, .. } => {
            production_reads_resolution_color(production)
        }
        AddManaEffectNode::Constrained(node) => node.reads_resolution_color(),
        _ => false,
    }
}

impl ManaProgramFacts {
    pub(in crate::oracle::canonical) fn from_effect_sequence(
        sequence: &EffectSequenceNode,
    ) -> Self {
        let leading_color_choice = matches!(
            sequence.effects.as_slice(),
            [
                LocalEffectNode::Choose(ChooseInstructionNode {
                    domain: ChoiceDomainNode::Color,
                    ..
                }),
                LocalEffectNode::AddMana(production),
                ..
            ] if production_reads_resolution_color(production)
        );
        Self {
            immediate_mana_actions: sequence
                .effects
                .iter()
                .filter(|effect| produces_mana_while_resolving(effect))
                .count(),
            first_action_produces_mana: leading_color_choice
                || sequence
                    .effects
                    .first()
                    .is_some_and(produces_mana_while_resolving),
            moves_library: sequence.effects.iter().any(moves_cards_to_or_from_library),
            leading_color_choice,
            color_choice_folded: false,
            single_direct_production: matches!(
                sequence.effects.as_slice(),
                [effect] if produces_mana_while_resolving(effect)
            ),
        }
    }

    /// Records whether the lowering folded a leading color choice into the
    /// production (`fold_resolution_color_into_production`).
    pub(in crate::oracle::canonical) fn with_folded_color_choice(mut self, folded: bool) -> Self {
        self.color_choice_folded = folded;
        self
    }

    /// The caller has already established an activated, non-loyalty
    /// envelope. These remaining criteria are execution facts, not hints.
    pub(in crate::oracle::canonical) fn qualifies_as_mana_ability(
        &self,
        costs: &ActivationCostSequenceNode,
        requires_target: bool,
    ) -> bool {
        ManaAbilityQualificationFacts {
            could_add_mana: self.immediate_mana_actions > 0,
            has_targets: requires_target,
            // This caller's activated envelope excludes loyalty abilities.
            is_loyalty: false,
            effects_cross_library: self.moves_library,
            costs_cross_library: costs_move_cards_to_or_from_library(costs),
        }
        .qualifies()
    }
}

/// The current mana backend produces one selected output before executing
/// non-mana followups. These limits are execution failures, not permission to
/// fall back to a legacy rule that drops or reorders required actions.
pub(in crate::oracle::canonical) fn require_supported_mana_program(
    cursor: &mut OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
    facts: &ManaProgramFacts,
) -> MachineResult<()> {
    cursor.enter("program.mana.backend-effect-order");
    cursor.require(
        facts.immediate_mana_actions == 1 && facts.first_action_produces_mana,
        "one immediate mana-production action before its non-mana followups; the current mana backend cannot sequence multiple or later production actions",
    )?;
    cursor.enter("program.mana.backend-color-choice");
    cursor.require(
        !facts.leading_color_choice || facts.color_choice_folded,
        "a leading color choice whose only reader is the production after it",
    )?;
    // `Exile this card from your hand: Add {G}.` (CR 605.1a, 602.2): a mana
    // ability activated from the hand, paid with its source, whose one
    // direct production the off-battlefield mana executor runs.
    let hand_exile_source = costs.costs.iter().any(|cost| {
        matches!(
            cost,
            LocalActivationCostNode::ExileSelf(ExileSelfCostNode {
                source_zone: ExileSelfSourceZone::Hand
            })
        )
    });
    if hand_exile_source {
        cursor.enter("program.mana.hand-source-production");
        cursor.require(
            facts.single_direct_production,
            "one direct production instruction for a mana ability activated from the hand",
        )?;
    }
    require_mana_cost_context(cursor, costs, hand_exile_source)
}

/// Shared backend payment boundary for both sequence programs and specialized
/// conditional mana parents. Producing a declaration does not make variable
/// mana payment or a hand-source mana activation executable in this backend.
pub(in crate::oracle::canonical) fn require_supported_mana_cost_context(
    cursor: &mut OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
) -> MachineResult<()> {
    require_mana_cost_context(cursor, costs, false)
}

/// `hand_exile_source`: the caller proved the one-production shape of a
/// hand-activated mana ability, whose exile-self cost the off-battlefield
/// executor pays (`apply_activated_exile_source_costs`).
fn require_mana_cost_context(
    cursor: &mut OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
    hand_exile_source: bool,
) -> MachineResult<()> {
    cursor.enter("program.mana.backend-cost-context");
    cursor.require(
        costs.costs.iter().all(|cost| {
            let admitted_hand_exile = hand_exile_source
                && matches!(
                    cost,
                    LocalActivationCostNode::ExileSelf(ExileSelfCostNode {
                        source_zone: ExileSelfSourceZone::Hand
                    })
                );
            admitted_hand_exile
                || !matches!(
                cost,
                LocalActivationCostNode::DiscardSelf(_)
                    | LocalActivationCostNode::ExileSelf(_)
                    // The mana activation backend pays neither chosen card
                    // exile nor counters spread over controlled permanents.
                    | LocalActivationCostNode::ExileCards(_)
                    | LocalActivationCostNode::RemoveControlledCounters(_)
                    // Nor a keyword-action cost (collect evidence, forage,
                    // waterbend): only the battlefield activation path pays it.
                    | LocalActivationCostNode::KeywordAction(_)
            ) && !matches!(cost, LocalActivationCostNode::PayMana(mana) if mana.contains_variable_x())
                // Nor a random discard: the engine selects it only while
                // paying a non-mana activation.
                && !matches!(cost, LocalActivationCostNode::DiscardCard(discard)
                    if discard.method == CollectionSelectionMethod::Random)
        }),
        "battlefield mana costs without an unresolved variable payment; hand-zone, graveyard-zone and variable mana activation support require backend context",
    )
}

/// `Choose a color. Add N mana of that color` (CR 106.1b, 608.2d): a color
/// choice whose only reader is the production right after it is that
/// production's own color decision, exactly the ordinary `chooseColor`
/// production (its amount may still read the chosen color: devotion to
/// that color). Folds the pair into that one production and returns whether
/// it did; any other reader of the color keeps both instructions.
pub(in crate::oracle::canonical) fn fold_resolution_color_into_production(
    effects: &mut Vec<Value>,
) -> bool {
    let Some(index) = effects.iter().position(|effect| {
        effect["kind"].as_str() == Some("chooseColor")
            && effect["id"].as_str()
                == Some(crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION)
    }) else {
        return false;
    };
    let Some(production) = effects.get(index + 1) else {
        return false;
    };
    if production["kind"].as_str() != Some("addMana")
        || production["player"] != effects[index]["player"]
    {
        return false;
    }
    let Some(folded) = chosen_color_production(&production["mana"]) else {
        return false;
    };
    let mut rest = production.clone();
    rest["mana"] = Value::Null;
    let other_reader = super::resolution_choice::references_resolution_color(&rest)
        || effects.iter().enumerate().any(|(at, effect)| {
            at != index
                && at != index + 1
                && super::resolution_choice::references_resolution_color(effect)
        });
    if other_reader {
        return false;
    }
    effects[index + 1]["mana"] = folded;
    effects.remove(index);
    true
}

/// The ordinary color choice equal to one one-type group of the chosen
/// color: `{ kind: chooseColor, amount }`.
fn chosen_color_production(mana: &Value) -> Option<Value> {
    if mana["kind"].as_str() != Some(CHOOSE_MANA_GROUPS) || mana.get("distinctGroupTypes").is_some()
    {
        return None;
    }
    let [group] = mana["groups"].as_array()?.as_slice() else {
        return None;
    };
    (group["distribution"].as_str() == Some("oneType")
        && group["types"]["kind"].as_str() == Some("chosenColor")
        && group["types"]["decisionId"].as_str()
            == Some(crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION))
    .then(|| json!({ "kind": "chooseColor", "amount": group["amount"].clone() }))
}

#[cfg(test)]
#[path = "mana_program_support_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mana_qualification_tests.rs"]
mod qualification_tests;
