use super::*;
use crate::oracle::syntax::recognize_oracle_entities;
fn parse(text: &str) -> MachineResult<FlashbackKeywordNode> {
    let tokens = recognize_oracle_entities(text);
    recognize_flashback_keyword(&mut OracleTokenCursor::new("test.flashback", &tokens))
}
#[test]
fn fixed_flashback_cost_borrows_shared_mana_symbols_and_optional_reminder() {
    // `{X}{R}`: the X the spell announces; the card composition proves
    // that the face announces it.
    for cost in ["{2}{R}", "{0}", "{S}{W/U}", "{3}{B/P}", "{X}{R}"] {
        for suffix in [
            "",
            " (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            " (You may cast this card from your graveyard for its flashback cost and any additional costs. Then exile it.)",
        ] {
            let text = format!("Flashback {cost}{suffix}");
            let node = parse(&text).unwrap();
            let [LocalActivationCostNode::PayMana(mana)] = node.costs.costs.as_slice() else {
                panic!("{text}: one mana payment");
            };
            assert_eq!(mana.as_oracle_cost(), cost);
        }
    }
}
#[test]
fn a_nonmana_payment_after_the_first_mana_payment_is_part_of_the_cost() {
    let node = parse("Flashback {1}, Pay 3 life.").unwrap();
    let [
        LocalActivationCostNode::PayMana(_),
        LocalActivationCostNode::PayLife(_),
    ] = node.costs.costs.as_slice()
    else {
        panic!("a mana payment, then a life payment");
    };
    // A second mana payment is neither summed nor ignored.
    assert!(parse("Flashback {1}, {R}.").is_err());
}

#[test]
fn unsupported_costs_and_hostile_reminders_never_become_prefix_coverage() {
    for text in [
        "Flashback {X}{NOPE}",
        "Flashback Pay 3 life.",
        "Flashback Sacrifice a creature.",
        "Flashback {2}{R} (You may cast this card from your hand for its flashback cost. Then exile it.)",
        "Flashback {2}{R} (You may cast this card from your graveyard for its flashback cost. Then return it.)",
        "Flashback {2}{R}. Draw a card.",
        "Flashback {2}{R} (Then exile it.)",
        "Flashback {2}{R} (You may cast this card from your graveyard for its flashback cost and any other costs. Then exile it.)",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}
