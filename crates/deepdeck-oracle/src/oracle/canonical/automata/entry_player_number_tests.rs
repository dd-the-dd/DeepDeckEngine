use super::*;
use crate::oracle::syntax::recognize_entities;

fn domain(text: &str) -> MachineResult<Option<EntryChoiceDomain>> {
    let tokens = recognize_entities(text);
    recognize_player_or_number(&mut OracleTokenCursor::new("entry-value-test", &tokens))
}

#[test]
fn players_and_number_ranges_are_typed_domains() {
    let number = |minimum, maximum| EntryChoiceDomain::Number { minimum, maximum };
    for (text, expected) in [
        (
            "player",
            EntryChoiceDomain::Player {
                opponents_only: false,
            },
        ),
        (
            "opponent",
            EntryChoiceDomain::Player {
                opponents_only: true,
            },
        ),
        ("number", number(0, None)),
        ("number between 1 and 10", number(1, Some(10))),
        ("number greater than 0", number(1, None)),
    ] {
        assert_eq!(domain(text).expect(text), Some(expected), "{text}");
    }
    assert_eq!(domain("color").expect("another domain"), None);
}

#[test]
fn an_inverted_range_is_refused() {
    let failure = domain("number between 7 and 2").expect_err("an empty range");
    assert_eq!(failure.state, "replacement.entry-choice.number.range");
}

#[test]
fn a_list_picked_at_random_keeps_its_numbers() {
    let read = |text: &str| {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("entry-random-number-test", &tokens);
        assert!(random_number_list_starts(&cursor), "{text}");
        recognize_random_number_list(&mut cursor)
    };
    for (text, values) in [
        ("2, 3, or 4 at random", vec![2, 3, 4]),
        ("1 or 2 at random", vec![1, 2]),
    ] {
        assert_eq!(
            read(text).expect(text),
            EntryChoiceDomain::NumberAtRandom { values },
            "{text}"
        );
    }
    // Without `at random` the player would choose; a repeated number would
    // weigh the draw.
    for text in ["2, 3, or 4", "2, 2, or 4 at random", "2, 3 at random"] {
        assert!(read(text).is_err(), "{text}");
    }
}
