//! Antecedent consumers (batch 13): a reciprocal `each other` relates the
//! program's two declared objects, a slot declared once per member of a
//! player frame is a set after the frame, the producing instruction of an
//! outcome feeds the numeric property reads of its body, a positive type
//! test narrows an `any target` declaration, and a cast record is never
//! carried onto the permanent its spell becomes. Card-level evidence
//! (exact, sibling and near-miss Oracle texts) lives in the parser fixture
//! `antecedent-consumers-batch13.json`; the runtime proofs in the runtime
//! fixtures `antecedent-bindings/*-batch13.json`.
use serde_json::Value;

use super::super::{
    ActionResultReference, ActionResultVerb, BoundPlayerReference, GrammaticalNumber,
    ObjectCardType, ObjectControllerScope, ObjectKind, ObjectPredicate, ObjectSubjectAntecedent,
    PermanentEffectReference, RelatedPlayer, TargetBinding, TargetNominal, TargetSelector,
};
use super::{
    ActionResultObject, BindingEnvironment, CAST_SPELL_PERMANENT_UNCARRIED,
    DeclaredTargetAntecedent, ObjectSetAntecedent, ObjectSetDenotation, PRIOR_STEP_RESULT_OFFSET,
    RECIPROCAL_PAIR_MISSING, RECIPROCAL_PAIR_SET, prior_step_possessive_antecedent,
    resolve_nominal_antecedent, resolve_pronoun_antecedent, resolve_reciprocal_object_pair,
};
use crate::oracle::{OracleCardParseRequest, parse_oracle_card_native};

const CREATURE: TargetNominal = TargetNominal::CardType(ObjectCardType::Creature);

fn creature() -> TargetSelector {
    TargetSelector::Object(ObjectPredicate::CardType(ObjectCardType::Creature))
}

fn declared(
    effect_index: usize,
    slot_index: usize,
    selector: TargetSelector,
) -> DeclaredTargetAntecedent {
    DeclaredTargetAntecedent {
        binding: TargetBinding {
            effect_index,
            slot_index,
        },
        selector,
    }
}

fn target(effect_index: usize, slot_index: usize) -> PermanentEffectReference {
    PermanentEffectReference::Target(TargetBinding {
        effect_index,
        slot_index,
    })
}

#[test]
fn reciprocal_pair_is_exactly_the_two_declared_objects() {
    let pair = BindingEnvironment {
        declared_objects: vec![declared(0, 0, creature()), declared(0, 1, creature())],
        ..BindingEnvironment::default()
    };
    assert_eq!(
        resolve_reciprocal_object_pair(&pair, Some(CREATURE)),
        Ok((target(0, 0), target(0, 1)))
    );
    // `they fight each other` states no nominal.
    assert_eq!(
        resolve_reciprocal_object_pair(&pair, None),
        Ok((target(0, 0), target(0, 1)))
    );
    // A nominal neither declaration guarantees names neither.
    let land = TargetNominal::CardType(ObjectCardType::Land);
    assert!(resolve_reciprocal_object_pair(&pair, Some(land)).is_err());
    // One or three declared objects are no pair: a committed diagnostic.
    let one = BindingEnvironment {
        declared_objects: vec![declared(0, 0, creature())],
        ..BindingEnvironment::default()
    };
    let three = BindingEnvironment {
        declared_objects: vec![
            declared(0, 0, creature()),
            declared(0, 1, creature()),
            declared(1, 0, creature()),
        ],
        ..BindingEnvironment::default()
    };
    assert_eq!(
        resolve_reciprocal_object_pair(&one, Some(CREATURE)),
        Err(RECIPROCAL_PAIR_MISSING)
    );
    assert_eq!(
        resolve_reciprocal_object_pair(&three, Some(CREATURE)),
        Err(RECIPROCAL_PAIR_MISSING)
    );
    // The set the preceding action produced is the nearer plural
    // antecedent; its members are not named one by one.
    let after_set = BindingEnvironment {
        objects: Some(ObjectSetAntecedent {
            denotes: ObjectSetDenotation::Bound(PermanentEffectReference::TargetSet(
                TargetBinding {
                    effect_index: 1,
                    slot_index: 0,
                },
            )),
            selector: Some(creature()),
            number: GrammaticalNumber::Plural,
            tokens: false,
        }),
        ..pair
    };
    assert_eq!(
        resolve_reciprocal_object_pair(&after_set, Some(CREATURE)),
        Err(RECIPROCAL_PAIR_SET)
    );
}

#[test]
fn a_slot_restricted_to_the_iterated_player_is_declared_per_member() {
    use super::super::permanent_subject::selector_declared_per_member;
    let per_member = TargetSelector::ControlledObject {
        predicate: ObjectPredicate::CardType(ObjectCardType::Creature),
        controller: ObjectControllerScope::Player(RelatedPlayer::Bound(
            BoundPlayerReference::ActingPlayer,
        )),
    };
    assert!(selector_declared_per_member(&per_member));
    // Another controller relation declares one object, not one per member.
    let yours = TargetSelector::ControlledObject {
        predicate: ObjectPredicate::CardType(ObjectCardType::Creature),
        controller: ObjectControllerScope::AbilityController,
    };
    assert!(!selector_declared_per_member(&yours));
    assert!(!selector_declared_per_member(&creature()));
}

fn sacrificed_creature() -> ActionResultObject {
    ActionResultObject {
        reference: ActionResultReference {
            effect_index: PRIOR_STEP_RESULT_OFFSET,
            permanent: false,
        },
        selector: creature(),
        number: GrammaticalNumber::Singular,
        verb: Some(ActionResultVerb::Sacrificed),
    }
}

fn outcome_body() -> BindingEnvironment {
    let mut environment = BindingEnvironment {
        effect_index: Some(0),
        ..BindingEnvironment::default()
    };
    environment.frame.prior_step_result = Some(sacrificed_creature());
    environment
}

#[test]
fn an_outcome_body_reads_its_producers_result_only_without_a_nearer_one() {
    let prior = sacrificed_creature().permanent_reference();
    let body = outcome_body();
    assert_eq!(prior_step_possessive_antecedent(&body), Some(prior));
    // An object the body itself selected or moved is nearer.
    let mut nearer = outcome_body();
    nearer.result_object = Some(ActionResultObject {
        reference: ActionResultReference {
            effect_index: 0,
            permanent: false,
        },
        selector: TargetSelector::Object(ObjectPredicate::ObjectKind(ObjectKind::Card)),
        number: GrammaticalNumber::Singular,
        verb: Some(ActionResultVerb::Discarded),
    });
    assert_eq!(prior_step_possessive_antecedent(&nearer), None);
    // A possessive names the program's singular object first.
    let mut subject = outcome_body();
    subject.object = Some(ObjectSubjectAntecedent {
        reference: target(0, 0),
        selector: Some(creature()),
    });
    assert_eq!(prior_step_possessive_antecedent(&subject), None);
    // Outside an outcome body there is no producer result at all.
    assert_eq!(
        prior_step_possessive_antecedent(&BindingEnvironment::default()),
        None
    );
}

#[test]
fn an_if_you_do_body_names_the_producers_declared_target_last() {
    let land = TargetSelector::Object(ObjectPredicate::CardType(ObjectCardType::Land));
    let prior = declared(PRIOR_STEP_RESULT_OFFSET, 0, land);
    let mut body = BindingEnvironment::default();
    body.frame.prior_step_target = Some(prior.clone());
    let land_nominal = TargetNominal::CardType(ObjectCardType::Land);
    assert_eq!(
        resolve_nominal_antecedent(&body, &[land_nominal], false),
        Ok(PermanentEffectReference::Target(prior.binding))
    );
    assert_eq!(
        resolve_pronoun_antecedent(&body),
        Ok(PermanentEffectReference::Target(prior.binding))
    );
    // A nominal the declaration does not guarantee does not name it.
    assert!(resolve_nominal_antecedent(&body, &[CREATURE], false).is_err());
    // The body's own singular antecedent stays nearer for a pronoun.
    let mut nearer = body.clone();
    nearer.object = Some(ObjectSubjectAntecedent {
        reference: target(0, 0),
        selector: Some(creature()),
    });
    assert_eq!(resolve_pronoun_antecedent(&nearer), Ok(target(0, 0)));
}

#[test]
fn a_cast_spell_is_not_the_permanent_it_becomes() {
    let mut cast = BindingEnvironment::default();
    cast.frame.event_spell = true;
    assert_eq!(
        resolve_nominal_antecedent(&cast, &[CREATURE], false),
        Err(CAST_SPELL_PERMANENT_UNCARRIED)
    );
    // Without a cast record the missing antecedent keeps its own diagnostic.
    let missing = resolve_nominal_antecedent(&BindingEnvironment::default(), &[CREATURE], false);
    assert!(missing.is_err());
    assert_ne!(missing, Err(CAST_SPELL_PERMANENT_UNCARRIED));
}

fn parse(type_line: &str, oracle: &str) -> (String, Vec<Value>, Vec<String>) {
    let request = OracleCardParseRequest {
        card_name: "Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card_native(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    let states = parsed
        .abilities
        .iter()
        .flat_map(|ability| ability.diagnostics.iter())
        .filter_map(|diagnostic| diagnostic.state.clone())
        .collect();
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    (parsed.status, rules, states)
}

/// Every lowered object of `rules` (at any depth) whose `kind` is `kind`.
fn effects_of_kind(rules: &[Value], kind: &str) -> Vec<Value> {
    fn collect(value: &Value, kind: &str, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some(kind) {
                    found.push(value.clone());
                }
                map.values().for_each(|child| collect(child, kind, found));
            }
            Value::Array(items) => items.iter().for_each(|child| collect(child, kind, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    rules
        .iter()
        .for_each(|rule| collect(rule, kind, &mut found));
    found
}

#[test]
fn an_if_you_do_body_reads_the_producers_object_by_its_recording() {
    // A recording producer: the milled card is bound by the mill itself.
    let (status, rules, states) = parse(
        "Sorcery",
        "You may mill a card. If you do, draw cards equal to that card's mana value.",
    );
    assert_eq!(status, "canonical", "{states:?}");
    let mills = effects_of_kind(&rules, "mill");
    let [mill] = mills.as_slice() else {
        panic!("one recording mill: {rules:#?}");
    };
    let binding = mill["bind"].as_str().expect("the mill is recorded");
    let reads = effects_of_kind(&rules, "manaValueOf");
    let [read] = reads.as_slice() else {
        panic!("one mana-value read: {rules:#?}");
    };
    assert_eq!(read["object"]["binding"], binding);
    // A bound producer: the revealed card keeps the reveal's own binding.
    let (status, rules, states) = parse(
        "Sorcery",
        "You may reveal the top card of your library. If you do, draw cards equal to that card's mana value.",
    );
    assert_eq!(status, "canonical", "{states:?}");
    let reveals = effects_of_kind(&rules, "revealCards");
    let [reveal] = reveals.as_slice() else {
        panic!("one reveal: {rules:#?}");
    };
    let reads = effects_of_kind(&rules, "manaValueOf");
    let [read] = reads.as_slice() else {
        panic!("one mana-value read: {rules:#?}");
    };
    assert_eq!(read["object"]["binding"], reveal["cards"]["binding"]);
    // No cross-connector reader is left pending in either program.
    let pending = format!("actionResult:{PRIOR_STEP_RESULT_OFFSET}");
    assert!(!serde_json::to_string(&rules).unwrap().contains(&pending));
}

#[test]
fn a_declined_or_cost_producer_publishes_no_result() {
    // A declined producer selected nothing the outcome could read.
    let oracle = "You may reveal the top card of your library. If you don't, each opponent loses life equal to that card's mana value.";
    let (status, _, states) = parse("Sorcery", oracle);
    assert_ne!(status, "canonical", "{oracle}");
    assert!(
        states
            .iter()
            .any(|state| state == "numeric.genitive.antecedent"),
        "{oracle}: {states:?}"
    );
    // `You may sacrifice a creature. If you do` is the same optional
    // resolution cost with or without a read of the sacrificed object
    // (`If you do, draw a card` lowers there too): the paid creature is
    // bound when the cost is paid, and the `If you do` body reads its power
    // as last known information (CR 608.2h).
    let (status, rules, states) = parse(
        "Sorcery",
        "You may sacrifice a creature. If you do, draw cards equal to that creature's power.",
    );
    assert_eq!(status, "canonical", "{states:?}");
    let programs = effects_of_kind(&rules, "optionalPayCostPerformEffects");
    let [program] = programs.as_slice() else {
        panic!("one optional cost program: {rules:#?}");
    };
    assert_eq!(program["cost"]["kind"], "sacrificePermanent");
    let reads = effects_of_kind(&rules, "powerOf");
    let [read] = reads.as_slice() else {
        panic!("one power read: {rules:#?}");
    };
    assert_eq!(read["object"]["binding"], program["bindPaidObject"]);
}

#[test]
fn reciprocal_fight_lowers_to_the_two_declared_slots() {
    let (status, rules, states) = parse(
        "Sorcery",
        "Choose target creature you control and target creature you don't control. Then those creatures fight each other.",
    );
    assert_eq!(status, "canonical", "{states:?}");
    let fights = effects_of_kind(&rules, "fightPermanents");
    let [fight] = fights.as_slice() else {
        panic!("one fight: {rules:#?}");
    };
    assert_eq!(fight["first"]["kind"], "chosenTarget");
    assert_eq!(fight["second"]["kind"], "chosenTarget");
    assert_ne!(fight["first"]["id"], fight["second"]["id"]);
}

#[test]
fn per_member_declarations_are_one_set_after_the_player_frame() {
    let (status, rules, states) = parse(
        "Sorcery",
        "For each opponent, tap up to one target creature that player controls. Put a stun counter on each of those creatures.",
    );
    assert_eq!(status, "canonical", "{states:?}");
    // The frame distributes the slot; the later set reads every declared
    // permanent of it, never one member.
    let sets = effects_of_kind(&rules, "chosenTargets");
    assert!(sets.len() >= 2, "{rules:#?}");
    assert!(
        effects_of_kind(&rules, "chosenTarget").is_empty(),
        "{rules:#?}"
    );
}
