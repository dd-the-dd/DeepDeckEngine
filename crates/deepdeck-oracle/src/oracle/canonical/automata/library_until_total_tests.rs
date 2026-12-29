use super::*;
use crate::oracle::syntax::recognize_entities;

fn read(text: &str, verb: CardCollectionVerb) -> MachineResult<Option<NumericExpression>> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("exile-until-total", &tokens);
    let stop = recognize_exiled_total_stop(&mut cursor, verb)?;
    if stop.is_some() {
        cursor.consume(".")?;
        cursor.finish()?;
    }
    Ok(stop)
}

#[test]
fn the_exiling_player_is_restated_in_every_printed_form() {
    for (text, total) in [
        ("you exile cards with total mana value 4 or greater.", 4),
        (
            "that player has exiled cards with total mana value 20 or greater.",
            20,
        ),
        (
            "you have exiled cards with total mana value 5 or greater this way.",
            5,
        ),
    ] {
        assert_eq!(
            read(text, CardCollectionVerb::Exiled)
                .unwrap_or_else(|failure| panic!("{text}: {failure:?}")),
            Some(NumericExpression::from(total)),
            "{text}"
        );
    }
}

#[test]
fn a_matching_card_is_another_condition_and_an_upper_bound_is_refused() {
    assert_eq!(
        read("you exile a nonland card.", CardCollectionVerb::Exiled).unwrap(),
        None
    );
    let failure = read(
        "you exile cards with total mana value 4 or less.",
        CardCollectionVerb::Exiled,
    )
    .expect_err("an upper bound never stops an exile");
    assert_eq!(failure.state, "card-action.exile-until.total.direction");
}
