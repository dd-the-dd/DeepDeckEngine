//! `each opponent who cast a spell this turn` / `who didn't cast a spell
//! this turn` (CR 601.2i): the member restriction of a `filterPlayers`
//! population is the shared cast-history count of each member, read from
//! this turn's spell-cast events, as the parser lowers the relative.
use super::*;

fn opponents_by_cast_count(operator: &str, value: i64) -> Value {
    json!({
        "kind": "filterPlayers",
        "players": {"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
        "where": {
            "kind": "compare",
            "operator": operator,
            "left": {
                "kind": "countEventsThisTurn",
                "event": "spellCast",
                "player": {"kind": "quantifiedPlayer"},
                "where": null,
            },
            "right": {"kind": "integer", "value": value},
        },
    })
}

#[test]
fn opponents_who_cast_a_spell_this_turn_are_read_per_member() {
    let mut engine = test_engine(3);
    let cast = opponents_by_cast_count(">=", 1);
    let did_not_cast = opponents_by_cast_count("<=", 0);
    assert_eq!(engine.population_member_count(&cast, "player-0"), Some(0));
    assert_eq!(
        engine.population_member_count(&did_not_cast, "player-0"),
        Some(2)
    );
    // The controller's own spell does not make an opponent a caster.
    engine.record_event(
        "spellCast",
        Some("player-0".to_string()),
        Some("own".to_string()),
        json!({}),
    );
    assert_eq!(engine.population_member_count(&cast, "player-0"), Some(0));
    engine.record_event(
        "spellCast",
        Some("player-2".to_string()),
        Some("bolt".to_string()),
        json!({}),
    );
    assert_eq!(engine.population_member_count(&cast, "player-0"), Some(1));
    assert_eq!(
        engine.population_member_count(&did_not_cast, "player-0"),
        Some(1)
    );
    // A spell of an earlier turn is not this turn's history.
    engine.state.turn_number += 1;
    assert_eq!(engine.population_member_count(&cast, "player-0"), Some(0));
}
