//! Runtime proofs of `Each mode must target a different player.` (CR 115.3,
//! 700.2b), from the rules real Oracle text parses to.
use super::parsed_card_support::{parsed_rules, permanent, put_permanent};
use super::*;

fn declared_players(players: usize) -> Vec<Vec<TargetRef>> {
    let mut engine = test_engine(players);
    let rules = parsed_rules(
        "Vindictive Lich",
        "Creature \u{2014} Zombie Wizard",
        "{3}{B}",
        "When this creature dies, choose one or more. Each mode must target a different player.\n\u{2022} Target opponent sacrifices a creature of their choice.\n\u{2022} Target opponent discards two cards.\n\u{2022} Target opponent loses 5 life.",
    );
    put_permanent(
        &mut engine,
        0,
        "lich",
        "Creature \u{2014} Zombie Wizard",
        rules.clone(),
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = permanent(&engine, "lich").expect("it is there").clone();
    engine
        .declarations_for_triggered_rule(&rules[0], "player-0", &source, &BTreeMap::new())
        .expect("the declarations enumerate")
        .expect("the trigger declares")
        .into_iter()
        .map(|declaration| declaration.targets.into_values().collect())
        .collect()
}

#[test]
fn one_opponent_bounds_the_choice_to_one_mode() {
    let declared = declared_players(2);
    assert_eq!(declared.len(), 3, "{declared:?}");
    assert!(declared.iter().all(|targets| targets.len() == 1));
}

#[test]
fn chosen_modes_never_share_a_player() {
    let declared = declared_players(4);
    assert!(declared.iter().any(|targets| targets.len() == 3));
    assert!(declared.iter().all(|targets| {
        targets
            .iter()
            .enumerate()
            .all(|(index, target)| !targets[..index].contains(target))
    }));
    // 3 modes over 3 opponents: 9 single, 3 pairs of 6, one triple of 6.
    assert_eq!(declared.len(), 9 + 18 + 6);
}
