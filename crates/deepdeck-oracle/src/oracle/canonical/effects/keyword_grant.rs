use super::super::*;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::oracle::canonical) struct LoweredTemporaryKeywordGrant {
    pub decision: Option<Value>,
    pub effects: Vec<Value>,
}

fn keyword_grant_target_supported(selector: &TargetSelector) -> bool {
    match selector {
        TargetSelector::Object(_) | TargetSelector::ControlledObject { .. } => true,
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(keyword_grant_target_supported)
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
    }
}

fn lower_keyword_grant_duration(duration: EffectDurationNode) -> Option<Value> {
    Some(match duration {
        EffectDurationNode::UntilEndOfCurrentTurn => {
            json!({ "kind": "untilEndOfCurrentTurn" })
        }
        EffectDurationNode::UntilNextTurn { player } => json!({
            "kind": "untilNextTurn",
            "player": match player {
                LocalPlayerReference::Controller => controller(),
                LocalPlayerReference::ControllerOfQualified(_)
            | LocalPlayerReference::Bound(_) => return None,
                LocalPlayerReference::ControllerOf(_) => {
                    unreachable!("keyword grant duration cannot require a target binding")
                }
            },
        }),
        // The engine's permanent grant belongs to the object it was granted
        // to; a new object does not keep it (CR 400.7).
        EffectDurationNode::Indefinite => json!({ "kind": "permanent" }),
        // CR 611.2b: a watched source state ends the grant
        // (`engine/condition_durations.rs`).
        EffectDurationNode::WhileSourceControlled => json!({ "kind": "whileSourceControlled" }),
        EffectDurationNode::WhileSourceTapped => json!({ "kind": "whileSourceTapped" }),
        EffectDurationNode::WhileSourceOnBattlefield => {
            json!({ "kind": "whileSourceOnBattlefield" })
        }
        // CR 611.2b: a counter on each affected object, watched per object
        // by the grant runtime (`engine/condition_durations.rs`).
        EffectDurationNode::WhileAffectedObjectHasCounter(counter) => json!({
            "kind": "whileAffectedObjectHasCounter",
            "counter": counter.as_str(),
        }),
        EffectDurationNode::UntilEndOfNextTurn { .. } => return None,
        // CR 511.3, 503.1: turn-structure windows the engine watches
        // (`engine/condition_durations.rs`).
        EffectDurationNode::UntilEndOfCombat => json!({ "kind": "untilEndOfCombat" }),
        EffectDurationNode::UntilNextUpkeep {
            player: LocalPlayerReference::Controller,
        } => json!({ "kind": "untilNextUpkeep", "player": controller() }),
        EffectDurationNode::UntilNextUpkeep { .. } => return None,
        // `perpetually`: the grant is the card's own, in every zone
        // (`engine/perpetual_modifications.rs`).
        EffectDurationNode::Perpetual => json!({ "kind": "perpetual" }),
        // No keyword grant has a created-turn lifetime so far.
        EffectDurationNode::DuringCreatedTurn => return None,
        // Only a control change watches a conjunction of windows so far.
        EffectDurationNode::WhileAll(_) => return None,
    })
}

/// Lowers both targeted and controller-scoped grants through one primitive
/// path. A modal parent may attach its selection condition to the optional
/// target decision and wrap the independent grantKeyword effects.
pub(in crate::oracle::canonical) fn lower_temporary_keyword_grant(
    grant: TemporaryKeywordGrantNode,
    target_id: &str,
) -> Option<LoweredTemporaryKeywordGrant> {
    let (decision, object) = match grant.objects {
        TemporaryKeywordGrantObjectsNode::Targets(targets) => {
            if targets.slots.len() != 1
                || targets.slots[0].cardinality.maximum != 1
                || !targets
                    .slots
                    .first()
                    .is_some_and(|slot| keyword_grant_target_supported(&slot.selector))
            {
                return None;
            }
            let slot = &targets.slots[0];
            let (_, candidates) = lower_target_slot_candidates(slot)?;
            (
                Some(target_decision(
                    target_id,
                    candidates,
                    i64::from(slot.cardinality.minimum),
                    i64::from(slot.cardinality.maximum),
                )),
                chosen_target(target_id),
            )
        }
        TemporaryKeywordGrantObjectsNode::ControlledSet(objects) => {
            if objects.controller != ObjectControllerScope::AbilityController {
                return None;
            }
            (
                None,
                json!({
                    "kind": "eachPermanent",
                    "player": controller(),
                    "where": lower_permanent_object_predicate(&objects.predicate),
                }),
            )
        }
    };
    let effects =
        // A declared permanent target is on the battlefield.
        lower_keyword_grant_to_object(
            &grant.keywords,
            &grant.abilities,
            &grant.duration,
            &object,
            true,
        )?;
    Some(LoweredTemporaryKeywordGrant { decision, effects })
}

/// The lowered battlefield operands a turn-window grant reaches: one object
/// (a target, the source, a bound, attached or observed object), the
/// declared targets of a slot, a bound set or a permanent query. The
/// runtime fixes the members when the grant begins (CR 611.2c).
fn turn_window_grant_operand(object: &Value) -> bool {
    matches!(
        object["kind"].as_str(),
        Some(
            "chosenTarget"
                | "chosenTargets"
                | "self"
                | "abilitySource"
                | "eachPermanent"
                | "boundObjects"
                | "boundObject"
                | "singleBoundObject"
                | "attachedObject"
                | "attachedPermanent"
                | "observedEventObject"
        )
    )
}

/// A quoted ability or a parameterized keyword is granted as one complete
/// rule of the affected object (CR 113.1), and one shared answer decides
/// whether the runtime can record it for the duration. The engine appends it
/// to each affected object's rules: until end of turn or until the
/// controller's next turn on any battlefield operand (each member's rule
/// reads itself as `self`, CR 611.2c fixes the members on resolution), for
/// a watched window on one object, and indefinitely on one object or a bound
/// set (`This Saga gains "..."`, CR 611.2a), lost when it changes zones (CR
/// 400.7).
pub(in crate::oracle::canonical) fn quoted_ability_grantable(
    rule: &Value,
    object: &Value,
    duration: &Value,
) -> bool {
    let single = matches!(
        object["kind"].as_str(),
        Some("chosenTarget" | "self" | "abilitySource")
    );
    let temporary = matches!(
        duration["kind"].as_str(),
        Some("untilEndOfCurrentTurn" | "untilNextTurn")
    );
    let indefinite_single = duration["kind"].as_str() == Some("permanent") && single;
    // `perpetually` (Alchemy): the rule becomes one of each card's own, in
    // every zone, fixed per card when the effect begins (CR 611.2c).
    if duration["kind"].as_str() == Some("perpetual") {
        return matches!(
            rule["kind"].as_str(),
            Some(
                "triggeredAbility"
                    | "activatedAbility"
                    | "manaAbility"
                    | "keywordAbility"
                    | "staticAbility"
            )
        );
    }
    // A watched window (CR 611.2b) is recorded on one object with its watch:
    // a target, the source, or the one permanent an earlier action of the
    // program bound (`Return target creature card ... to the battlefield.
    // For as long as that creature has a mannequin counter on it, it has`).
    let watched_single = (single
        || (object["kind"].as_str() == Some("singleBoundObject") && object["binding"].is_string()))
        && matches!(
            duration["kind"].as_str(),
            Some(
                "whileSourceControlled"
                    | "whileSourceTapped"
                    | "whileSourceOnBattlefield"
                    | "whileAffectedObjectHasCounter"
            )
        );
    if watched_single {
        return matches!(
            rule["kind"].as_str(),
            Some(
                "triggeredAbility"
                    | "activatedAbility"
                    | "manaAbility"
                    | "keywordAbility"
                    | "staticAbility"
            )
        );
    }
    // The permanents an earlier action of the program put onto the
    // battlefield (`put all creature cards exiled with Gisa onto the
    // battlefield ... They gain decayed`): an indefinite grant to each of
    // them, fixed when the effect begins (CR 611.2c).
    let bound = matches!(
        object["kind"].as_str(),
        Some("boundObjects" | "singleBoundObject" | "boundObject")
    ) && object["binding"].is_string();
    if bound && duration["kind"].as_str() == Some("permanent") {
        return matches!(
            rule["kind"].as_str(),
            Some(
                "triggeredAbility"
                    | "activatedAbility"
                    | "manaAbility"
                    | "keywordAbility"
                    | "staticAbility"
            )
        );
    }
    (temporary || indefinite_single)
        && (single || (temporary && turn_window_grant_operand(object)))
        && match rule["kind"].as_str() {
            // A granted parameterized keyword (Ward, protection, toxic N) is
            // one complete keyword rule of the affected object (CR 702.1).
            Some(
                "triggeredAbility"
                | "activatedAbility"
                | "manaAbility"
                | "keywordAbility"
                | "keywordAbilityGroup",
            ) => true,
            Some("staticAbility") => single || temporary,
            // The abilities printed below the granting one (CR 702.165a):
            // the card composition grants each of them through this same
            // check once they are compiled.
            Some(PRINTED_ABILITIES_BELOW_RULE) => single && temporary,
            _ => false,
        }
}

pub(in crate::oracle::canonical) fn lower_keyword_grant_to_object(
    keywords: &[GrantedKeyword],
    abilities: &[QuotedAbilityNode],
    duration: &EffectDurationNode,
    object: &Value,
    on_battlefield: bool,
) -> Option<Vec<Value>> {
    // An indefinite grant writes to a battlefield permanent (CR 611.2a,
    // 400.7). Only object expressions that denote battlefield permanents
    // take it; a card in exile, a graveyard or on the stack (`it gains
    // suspend`) stays explicitly unsupported instead of writing nowhere. A
    // spell's own source is refused by the spell program, which knows it is
    // one.
    if *duration == EffectDurationNode::Indefinite && !on_battlefield {
        return None;
    }
    let duration = lower_keyword_grant_duration(duration.clone())?;
    let mut effects = keywords
        .iter()
        .map(|keyword| {
            json!({
                "kind":"grantKeyword", "object":object,
                "keyword":keyword.canonical_name(), "duration":duration,
            })
        })
        .collect::<Vec<_>>();
    let mut color_chosen = false;
    for ability in abilities {
        if ability.rule["kind"] == KEYWORD_CHOICE_RULE {
            effects.extend(lower_keyword_choice_grant(
                &ability.rule,
                object,
                &duration,
            )?);
            continue;
        }
        if !quoted_ability_grantable(&ability.rule, object, &duration) {
            return None;
        }
        let mut rule = ability.rule.clone();
        if contains_resolution_color_choice(&rule) {
            // `protection from the color of your choice` (CR 608.2d): the
            // controller chooses one color as the grant resolves, before the
            // object gains the rule, which reads it as the shared
            // chosen-color predicate. One choice serves every granted rule.
            if !color_chosen {
                effects.insert(0, super::resolution_choice::lower_color_choice());
                color_chosen = true;
            }
            // `colorless or from the color of your choice` (CR 105.2c): the
            // same choice also offers colorless.
            if resolution_color_choice_offers_colorless(&rule) {
                effects[0]["includeColorless"] = json!(true);
            }
            bind_resolution_color_choice(&mut rule);
        }
        effects.push(json!({
            "kind":"grantAbility", "object":object,
            "ability":rule, "duration":duration,
        }));
    }
    Some(effects)
}

/// `gains your choice of K, K, or K` (CR 608.2d): the controller chooses
/// one option as the grant resolves, then the object gains the chosen
/// keyword. The choice is the generic `chooseOption` decision; the grant is
/// the ordinary `grantKeyword` whose keyword reads that decision among the
/// same options. The decision is named after the granted object so two
/// grants of one program never share it.
fn lower_keyword_choice_grant(
    rule: &Value,
    object: &Value,
    duration: &Value,
) -> Option<Vec<Value>> {
    let options = rule["options"].as_array()?;
    if options.len() < 2 || !options.iter().all(Value::is_string) {
        return None;
    }
    let owner = object["id"]
        .as_str()
        .or_else(|| object["binding"].as_str())
        .or_else(|| object["kind"].as_str())?;
    let id = format!("{owner}:keywordChoice");
    Some(vec![
        json!({
            "kind": "chooseOption",
            "id": id,
            "player": controller(),
            "options": options,
        }),
        json!({
            "kind": "grantKeyword",
            "object": object,
            "keyword": { "kind": "chosenOption", "decisionId": id, "options": options },
            "duration": duration,
        }),
    ])
}
