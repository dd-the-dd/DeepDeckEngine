//! Runtime proofs of `gets +1/-1 or -1/+1` (CR 608.2d), from the rules real
//! Oracle text parses to.
use super::parsed_card_support::{Asked, parsed_rules, permanent, put_permanent, run_effects};
use super::*;

fn shift(option: usize) -> (i32, i32) {
    let mut engine = test_engine(2);
    let rules = parsed_rules(
        "Endling",
        "Creature \u{2014} Zombie Shapeshifter",
        "{2}{B}{B}",
        "{1}: This creature gets +1/-1 or -1/+1 until end of turn.",
    );
    put_permanent(
        &mut engine,
        0,
        "endling",
        "Creature \u{2014} Zombie",
        rules.clone(),
    );
    let printed = &mut engine.state.players[0].battlefield[0].definition;
    printed.power = Some("3".to_string());
    printed.toughness = Some("3".to_string());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = permanent(&engine, "endling").expect("it is there").clone();
    let mut provider = Asked {
        answers: vec![option],
        players: Vec::new(),
    };
    run_effects(&mut engine, &rules[0], source, &mut provider);
    assert_eq!(
        provider.players,
        ["player-0"],
        "one choice of the controller"
    );
    let endling = permanent(&engine, "endling").expect("it stays").clone();
    (
        engine.current_power(&endling),
        engine.current_toughness(&endling),
    )
}

#[test]
fn exactly_the_chosen_change_applies() {
    assert_eq!(shift(0), (4, 2));
    assert_eq!(shift(1), (2, 4));
}
