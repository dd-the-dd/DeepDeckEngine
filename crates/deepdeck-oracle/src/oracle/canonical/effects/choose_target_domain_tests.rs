//! The declarations of `choose target ...` slots that are neither all
//! battlefield permanents nor one player (CR 115.1, 601.2c): one
//! `chooseTargets` per slot from the slot's own selector, a typed count, an
//! explicit refusal of a source exclusion, and the consumer proof.
use super::*;

fn slot(selector: TargetSelector) -> TargetSlot {
    TargetSlot {
        selector,
        cardinality: TargetCardinality::EXACTLY_ONE,
        exclude_source: false,
        count: None,
        chooser: TargetChooser::Controller,
        player_restriction: None,
    }
}

#[test]
fn a_stack_object_slot_is_declared_with_the_shared_stack_filter() {
    // `choose target spell or ability` (Flavor Judge's head) and `choose
    // target activated ability`: the stack-object predicate, not a permanent.
    let targets = TargetListNode {
        slots: vec![slot(TargetSelector::StackItem(StackItemPredicate::Union(
            vec![
                StackItemPredicate::Spell,
                StackItemPredicate::Ability(StackAbilityKind::Activated),
            ],
        )))],
    };
    let lowered = lower_declared_choice_targets(&targets, 2).expect("declared slot");
    let [(binding, decision)] = lowered.as_slice() else {
        panic!("one declaration: {lowered:?}");
    };
    assert_eq!(
        *binding,
        TargetBinding {
            effect_index: 2,
            slot_index: 0,
        }
    );
    assert_eq!(decision["kind"], "chooseTargets");
    assert_eq!(decision["id"], "effect2:chosenTarget0");
    assert_eq!(decision["candidates"]["kind"], "stackItems");
    assert_eq!(decision["minimum"], 1);
    assert_eq!(decision["maximum"], 1);
}

#[test]
fn several_players_take_the_slot_count_and_any_target_its_shared_domain() {
    // `choose any number of target players` (Officious Interrogation): the
    // unbounded count is the population of the candidates' domain.
    let mut players = slot(TargetSelector::Player(PlayerPredicate::Any));
    players.cardinality = TargetCardinality::EXPRESSED;
    players.count = Some(TargetCount {
        minimum: NumericExpression::from(0),
        maximum: TargetCountBound::Unbounded,
    });
    let lowered = lower_declared_choice_targets(
        &TargetListNode {
            slots: vec![players, slot(TargetSelector::Any)],
        },
        0,
    )
    .expect("declared slots");
    assert_eq!(lowered.len(), 2);
    assert_eq!(lowered[0].1["candidates"]["kind"], "players");
    assert_eq!(lowered[0].1["maximum"]["kind"], "countPlayers");
    assert_eq!(lowered[1].1["candidates"]["kind"], "anyTarget");
    assert_eq!(lowered[1].1["id"], "effect0:chosenTarget1");
}

#[test]
fn a_source_exclusion_is_refused_and_an_unread_declaration_is_detected() {
    // Near-miss: `choose another target player` names an earlier object.
    let mut another = slot(TargetSelector::Player(PlayerPredicate::Any));
    another.exclude_source = true;
    assert!(
        lower_declared_choice_targets(
            &TargetListNode {
                slots: vec![another],
            },
            0,
        )
        .is_err()
    );
    let ids = vec!["effect0:chosenTarget0".to_string()];
    let read = vec![json!({
        "kind": "counterStackObject",
        "object": {"kind": "chosenTarget", "id": "effect0:chosenTarget0"},
    })];
    assert!(every_declared_choice_target_is_read(&read, &ids));
    let unread = vec![json!({"kind": "drawCards", "count": 1})];
    assert!(!every_declared_choice_target_is_read(&unread, &ids));
}
