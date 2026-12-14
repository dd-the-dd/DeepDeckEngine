use super::super::*;

/// Lowers one independently recognized mana-production effect. Ability
/// envelopes remain responsible for deciding whether the effect belongs to a
/// spell, an activated ability, or a mana ability.
pub(in crate::oracle::canonical) fn lower_add_mana_effect(effect: &AddManaEffectNode) -> Value {
    let mana = match effect {
        AddManaEffectNode::Qualified { production, policy } => {
            let mut lowered = lower_add_mana_effect(production);
            lowered["spendRestriction"] = lower_mana_result_riders(policy);
            return lowered;
        }
        AddManaEffectNode::Fixed(effect) => json!(effect.mana.as_oracle_cost()),
        AddManaEffectNode::Counted(effect) => json!({
            "kind": "fixedMana",
            "symbol": effect.symbol.to_string(),
            "amount": lower_numeric_expression(&effect.amount)
                .expect("counted mana is built only from engine-evaluable counts"),
        }),
        AddManaEffectNode::Constrained(node) => lower_constrained_mana(node),
        // `{ kind: conditionalMana, condition, then, else }`: the runtime
        // checks the condition as the production resolves (CR 608.2c).
        AddManaEffectNode::Conditional(node) => json!({
            "kind": "conditionalMana",
            "condition": lower_condition(&node.condition),
            "then": lower_add_mana_effect(&node.replacement)["mana"].clone(),
            "else": lower_add_mana_effect(&node.replaced)["mana"].clone(),
        }),
        AddManaEffectNode::Choice(effect) => json!({
            "kind": "chooseOne",
            "options": effect
                .options
                .iter()
                .map(ManaCostNode::as_oracle_cost)
                .collect::<Vec<_>>(),
        }),
        AddManaEffectNode::AnyColor(effect) => json!({
            "kind": effect.runtime_mana_kind(),
            "amount": effect.amount,
        }),
        AddManaEffectNode::AnyColorAmount(effect) => json!({
            "kind": effect.runtime_mana_kind(),
            "amount": lower_numeric_expression(&effect.amount)
                .expect("an expression mana amount is admitted only when it lowers"),
        }),
        AddManaEffectNode::StoredColor(effect) => {
            // The resolution color id stays symbolic; the card-level binding
            // rebinds it to the source's entry choice (CR 614.12).
            let stored = json!({
                "kind": "storedColor",
                "decisionId": crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION,
                "amount": effect.amount,
            });
            if effect.alternatives.is_empty() {
                stored
            } else {
                let mut options = effect
                    .alternatives
                    .iter()
                    .map(|mana| json!(mana.as_oracle_cost()))
                    .collect::<Vec<_>>();
                options.push(stored);
                json!({ "kind": "chooseOne", "options": options })
            }
        }
        AddManaEffectNode::EachColor(effect) => {
            let mut colors = lower_color_set_query(&effect.colors);
            if effect.amount != 1 {
                colors["amount"] = json!(effect.amount);
            }
            colors
        }
        AddManaEffectNode::ScopedColor(effect) => match effect.domain {
            ManaChoiceDomain::CommanderColorIdentity => json!({
                "kind": "chooseCommanderColor",
                "amount": effect.amount,
            }),
            ManaChoiceDomain::LandTypesControlledByAbilityController => {
                json!({"kind":"manaTypesLandsYouControlCouldProduce","amount":effect.amount})
            }
            // The triggering mana ability's record carries what it produced.
            ManaChoiceDomain::EventProducedTypes => {
                json!({"kind":"manaTypesProducedByEvent","amount":effect.amount})
            }
            // CR 607.2a: the card composition pairs this reader with the
            // face's one exiling ability (`linkToSource`).
            ManaChoiceDomain::ObjectColors(ManaColorObject::LinkedExile) => json!({
                "kind": "linkedExiledCardColors",
                "object": {"kind": "cardExiledWithSource", "link": "pair"},
                "amount": effect.amount,
            }),
            ManaChoiceDomain::ObjectColors(ManaColorObject::Source) => json!({
                "kind": "objectColors",
                "object": {"kind": "self"},
                "amount": effect.amount,
            }),
            ManaChoiceDomain::LandColorsControlledBy(
                ObjectControllerScope::OpponentOfAbilityController,
            ) => json!({
                "kind": "manaColorsLandsOpponentsControlCouldProduce",
                "amount": effect.amount,
            }),
            ManaChoiceDomain::LandColorsControlledBy(ObjectControllerScope::AbilityController) => {
                unreachable!("the land-color-domain automaton currently requires an opponent")
            }
            ManaChoiceDomain::LandColorsControlledBy(
                ObjectControllerScope::NotAbilityController
                | ObjectControllerScope::EventPlayer
                | ObjectControllerScope::Player(_),
            ) => {
                unreachable!(
                    "the land-color-domain automaton does not accept a negative controller scope"
                )
            }
        },
    };

    json!({
        "kind": "addMana",
        "player": controller(),
        "mana": mana,
    })
}

/// The kind of a production of one or more constrained groups (CR 106.1b).
pub(in crate::oracle::canonical) const CHOOSE_MANA_GROUPS: &str = "chooseManaGroups";

/// `{ kind: chooseManaGroups, groups: [{ amount, types, distribution }],
/// distinctGroupTypes? }`. `types` lists the admitted mana type symbols, or
/// reads the color chosen on resolution (`chosenColor`), which the program
/// lowering proves and may fold into the ordinary color choice.
fn lower_constrained_mana(node: &ConstrainedManaNode) -> Value {
    let groups = node
        .groups
        .iter()
        .map(|group| {
            let amount = match &group.amount {
                ManaGroupAmount::Expression(amount) => lower_numeric_expression(amount)
                    .expect("a constrained mana amount is admitted only when it lowers"),
                // CR 700.5: the devotion to the color this group's choice
                // binds; the runtime evaluates it per chosen color.
                ManaGroupAmount::DevotionToChosenColor => json!({
                    "kind": "devotionToChosenColor",
                    "player": controller(),
                }),
            };
            let types = match &group.palette {
                ManaPaletteNode::Types(types) => json!(
                    types
                        .iter()
                        .map(|mana_type| mana_type.ir_symbol())
                        .collect::<Vec<_>>()
                ),
                ManaPaletteNode::ResolutionChosenColor => json!({
                    "kind": "chosenColor",
                    "decisionId": crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION,
                }),
            };
            json!({
                "amount": amount,
                "types": types,
                "distribution": match group.distribution {
                    ManaGroupDistribution::OneType => "oneType",
                    ManaGroupDistribution::AnyCombination => "anyCombination",
                    ManaGroupDistribution::PairwiseDifferent => "pairwiseDifferent",
                },
            })
        })
        .collect::<Vec<_>>();
    let mut value = json!({ "kind": CHOOSE_MANA_GROUPS, "groups": groups });
    if node.distinct_group_types {
        value["distinctGroupTypes"] = json!(true);
    }
    value
}

#[cfg(test)]
#[path = "mana_lowering_tests.rs"]
mod tests;
