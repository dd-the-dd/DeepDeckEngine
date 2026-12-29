use super::*;
use crate::oracle::syntax::recognize_entities;

/// Reads the condition after the `until` of a whole sentence.
fn read(text: &str, verb: CardCollectionVerb) -> MachineResult<Option<NumericExpression>> {
    let tokens = recognize_entities(text);
    let until = tokens
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case("until"))
        .expect("an until condition");
    let mut cursor = OracleTokenCursor::new("exile-until-total", &tokens);
    cursor.advance_to(until + 1)?;
    let stop = recognize_exiled_total_stop(&mut cursor, verb)?;
    if stop.is_some() {
        cursor.consume(".")?;
        cursor.finish()?;
    }
    Ok(stop)
}

const LIBRARY: &str = "cards from the top of";

#[test]
fn the_exiling_player_is_restated_in_every_printed_form() {
    for (text, total) in [
        (
            format!(
                "Exile {LIBRARY} your library until you exile cards with total mana value 4 or greater."
            ),
            4,
        ),
        (
            format!(
                "You exile {LIBRARY} your library until you have exiled cards with total mana value 5 or greater this way."
            ),
            5,
        ),
        (
            format!(
                "Each opponent exiles {LIBRARY} their library until that player has exiled cards with total mana value 20 or greater."
            ),
            20,
        ),
        (
            format!(
                "Draw a card. Target creature's controller exiles {LIBRARY} their library until that player has exiled cards with total mana value 7 or greater."
            ),
            7,
        ),
    ] {
        assert_eq!(
            read(&text, CardCollectionVerb::Exiled)
                .unwrap_or_else(|failure| panic!("{text}: {failure:?}")),
            Some(NumericExpression::from(total)),
            "{text}"
        );
    }
}

#[test]
fn a_player_not_proven_to_exile_the_cards_is_refused() {
    for text in [
        // The controller exiles; no player is named.
        format!(
            "Exile {LIBRARY} your library until that player has exiled cards with total mana value 20 or greater."
        ),
        // The controller exiles; the named player does something else.
        format!(
            "Target opponent draws a card. Exile {LIBRARY} your library until that player has exiled cards with total mana value 20 or greater."
        ),
        // Two players are named: `that player` may be either.
        format!(
            "Target opponent chooses another player. Target player exiles {LIBRARY} their library until that player has exiled cards with total mana value 20 or greater."
        ),
        format!(
            "Each player exiles {LIBRARY} an opponent's library until that player has exiled cards with total mana value 20 or greater."
        ),
        // `you` is not the opponent who exiles.
        format!(
            "Each opponent exiles {LIBRARY} their library until you have exiled cards with total mana value 20 or greater."
        ),
    ] {
        let failure = read(&text, CardCollectionVerb::Exiled).expect_err(&text);
        assert_eq!(
            failure.state, "card-action.exile-until.total.actor-proof",
            "{text}"
        );
    }
}

#[test]
fn a_matching_card_is_another_condition_and_an_upper_bound_is_refused() {
    assert_eq!(
        read(
            "Exile cards from the top of your library until you exile a nonland card.",
            CardCollectionVerb::Exiled
        )
        .unwrap(),
        None
    );
    let failure = read(
        "Exile cards from the top of your library until you exile cards with total mana value 4 or less.",
        CardCollectionVerb::Exiled,
    )
    .expect_err("an upper bound never stops an exile");
    assert_eq!(failure.state, "card-action.exile-until.total.direction");
}
