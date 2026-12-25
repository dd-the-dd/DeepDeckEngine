use super::*;

fn member(id: &str) -> Value {
    json!({"kind": "boundValue", "id": id})
}

#[test]
fn a_continuation_reading_a_member_result_joins_its_loop() {
    let players = json!({"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}});
    let mut effects = vec![json!({
        "kind": "forEachPlayer", "bind": "performer0", "players": players,
        "effects": [{"kind": "revealFromTopUntilCount", "bind": "revealedCards", "performer": member("performer0")}],
    })];
    let joined = push_player_loop(
        &mut effects,
        json!({
            "kind": "forEachPlayer", "bind": "performer1", "players": players,
            "effects": [{"kind": "moveCards", "cards": {"kind": "boundObjects", "binding": "revealedCards"}, "performer": member("performer1")}],
        }),
    );
    assert!(joined.is_ok());
    assert_eq!(effects.len(), 1);
    let body = effects[0]["effects"].as_array().unwrap();
    assert_eq!(body.len(), 2);
    assert_eq!(body[1]["performer"], member("performer0"));
}

#[test]
fn an_independent_continuation_or_another_population_stays_its_own_loop() {
    let opponents = json!({"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}});
    let first = json!({
        "kind": "forEachPlayer", "bind": "performer0", "players": opponents,
        "effects": [{"kind": "mill", "bind": "milled", "performer": member("performer0")}],
    });
    // `each opponent mills two cards, then draws a card`: no member result read.
    let mut effects = vec![first.clone()];
    push_player_loop(
        &mut effects,
        json!({"kind": "forEachPlayer", "bind": "performer1", "players": opponents,
               "effects": [{"kind": "drawCards", "performer": member("performer1")}]}),
    )
    .unwrap();
    assert_eq!(effects.len(), 2);
    // Another population reading the binding is not the same member: its
    // loop would read a binding that exists only inside the first loop.
    let mut effects = vec![first];
    let escaped = push_player_loop(
        &mut effects,
        json!({"kind": "forEachPlayer", "bind": "performer1", "players": {"kind": "eachPlayer"},
               "effects": [{"kind": "moveCards", "cards": {"kind": "boundObjects", "binding": "milled"}}]}),
    );
    assert!(escaped.is_err());
    assert_eq!(effects.len(), 1);
}

#[test]
fn a_member_result_read_after_its_loop_is_collected() {
    let exile = json!({
        "kind": "forEachPlayer", "bind": "performer0", "players": {"kind": "eachPlayer"},
        "effects": [{"kind": "exileFromTopUntil", "bind": "exiled", "stopCardBind": "match",
                     "performer": member("performer0")}],
    });
    let reads = |id: &str| {
        json!({"kind": "castAnyNumber", "cards": {"kind": "filterObjects",
        "objects": {"kind": "boundObjects", "binding": id}}})
    };
    for id in ["exiled", "match"] {
        let mut effects = vec![exile.clone(), reads(id)];
        publish_member_results(&mut effects).unwrap();
        assert_eq!(
            effects[0]["collect"],
            json!({"bind": id, "objects": {"kind": "boundObjects", "binding": id}})
        );
    }
    // Nothing reads it: nothing is collected.
    let mut effects = vec![exile.clone()];
    publish_member_results(&mut effects).unwrap();
    assert!(effects[0].get("collect").is_none());
    // Two distinct results have no single collection.
    let mut effects = vec![exile, reads("exiled"), reads("match")];
    assert!(publish_member_results(&mut effects).is_err());
}
