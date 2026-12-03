use super::*;
fn engine() -> GameEngine {
    let card: CardDefinition =
        serde_json::from_value(json!({"id":"filler","name":"Filler","typeLine":"Land","rules":[]}))
            .unwrap();
    GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![card.clone(); 4],
                })
                .collect(),
        },
        31517,
    )
    .unwrap()
}
#[test]
fn ability_actor_physical_controller_and_owner_are_distinct_player_roles() {
    let e = engine();
    let d: CardDefinition = serde_json::from_value(
        json!({"id":"source","name":"Source","typeLine":"Artifact","rules":[]}),
    )
    .unwrap();
    let mut source = card_instance("p0", &d, 800);
    source.controller = "p1".into();
    let context = PlayerQueryContext::source("p0", Some(&source));
    assert_eq!(
        context
            .resolve_ref(&e, &json!({"kind":"controllerOf","object":{"kind":"self"}}))
            .unwrap(),
        "p0"
    );
    assert_eq!(
        context
            .resolve_ref(
                &e,
                &json!({"kind":"controllerOfObject","object":{"kind":"self"}})
            )
            .unwrap(),
        "p1"
    );
    assert_eq!(
        context
            .resolve_ref(&e, &json!({"kind":"ownerOf","object":{"kind":"self"}}))
            .unwrap(),
        "p0"
    );
    assert_eq!(
        context
            .resolve_population(
                &e,
                &json!({"kind":"playersExcept","player":{"kind":"abilityController"}})
            )
            .unwrap(),
        vec!["p1"]
    );
}
#[test]
fn invalid_holder_shape_and_missing_producer_are_not_hidden_by_empty_zones() {
    let e = engine();
    let context = PlayerQueryContext::source("p0", None);
    let zone = json!({"kind":"graveyard","player":{"kind":"abilityController"},"players":{"kind":"eachPlayer"}});
    assert!(!zone_holders_supported(&zone));
    assert!(
        context
            .zone_holders(&e, &zone)
            .unwrap_err()
            .message()
            .contains("mutually exclusive")
    );
    assert!(
        context
            .resolve_ref(&e, &json!({"kind":"boundValue","id":"missing"}))
            .unwrap_err()
            .message()
            .contains("unresolved binding")
    );
    assert_eq!(
        context
            .zone_holders(
                &e,
                &json!({"kind":"graveyard","players":{"kind":"eachPlayer"}})
            )
            .unwrap(),
        vec!["p0", "p1"]
    );
}
#[test]
fn direct_binding_requires_player_even_when_object_relationship_would_have_a_controller() {
    let e = engine();
    let source = card_instance("p0", &e.state.players[0].library[0].definition, 801);
    let frame = StackObject {
        id: "scope".into(),
        controller: "p0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    for binding in [
        RuntimeBinding::Objects(vec![]),
        RuntimeBinding::Target(TargetRef::Permanent {
            instance_id: "absent".into(),
        }),
    ] {
        let bindings = BTreeMap::from([("holder".into(), binding)]);
        assert!(
            PlayerQueryContext::runtime(&frame, &bindings)
                .resolve_ref(&e, &json!({"kind":"boundValue","id":"holder"}))
                .unwrap_err()
                .message()
                .contains("binding is not a player")
        );
    }
    let bindings = BTreeMap::from([("holder".into(), RuntimeBinding::Player("p1".into()))]);
    assert_eq!(
        PlayerQueryContext::runtime(&frame, &bindings)
            .resolve_ref(&e, &json!({"kind":"boundValue","id":"holder"}))
            .unwrap(),
        "p1"
    );
}

/// `{W}, {T}: Choose target opponent who has more life than you do as you
/// activate this ability. You gain 3 life.` (Keeper of the Light), as the
/// parser lowers it: the member restriction rides on the player candidates.
fn restricted_opponent_target_rule() -> Value {
    json!({
        "kind": "activatedAbility",
        "source": {"kind": "self"},
        "costs": [{"kind": "tap", "object": {"kind": "self"}}],
        "declaration": {"kind": "castingDeclaration", "decisions": [{
            "id": "targetPlayer",
            "kind": "chooseTargets",
            "minimum": 1,
            "maximum": 1,
            "candidates": {
                "kind": "players",
                "where": {"kind": "isOpponentOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
                "memberRestriction": {"comparedWithController": {
                    "operator": ">",
                    "value": {"kind": "lifeTotal", "player": {"kind": "quantifiedPlayer"}},
                    "margin": 0,
                }},
            },
        }]},
        "effects": [{
            "kind": "gainLife",
            "player": {"kind": "controllerOf", "object": {"kind": "self"}},
            "amount": {"kind": "integer", "value": 3},
        }],
    })
}

#[test]
fn a_restricted_player_target_is_legal_only_while_its_comparison_with_the_controller_holds() {
    let mut e = engine();
    let rule = restricted_opponent_target_rule();
    let candidates = rule["declaration"]["decisions"][0]["candidates"].clone();
    assert!(player_candidate_restriction_supported(&candidates));
    let opponent = TargetRef::Player {
        player_id: "p1".into(),
    };
    // CR 115.1: with equal life no opponent is a legal target.
    assert_eq!(e.target_candidates("p0", &candidates), Some(vec![]));
    e.state.players[1].life = 25;
    assert_eq!(
        e.target_candidates("p0", &candidates),
        Some(vec![opponent.clone()])
    );
    // Declared while legal, then re-checked on resolution (CR 608.2b): the
    // controller gaining life makes the declared opponent illegal.
    let source = card_instance("p0", &e.state.players[0].library[0].definition, 802);
    let stack = StackObject {
        id: "restricted-target".into(),
        controller: "p0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: Some(rule),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([("targetPlayer".to_string(), opponent.clone())]),
    };
    assert!(e.target_is_legal_for_stack_object("targetPlayer", &opponent, &stack));
    e.state.players[0].life = 30;
    assert!(!e.target_is_legal_for_stack_object("targetPlayer", &opponent, &stack));
}

#[test]
fn a_comparison_margin_shifts_the_controller_measure_and_an_unknown_restriction_is_refused() {
    let mut e = engine();
    // `who has at least two more ... than you do`: member >= controller + 2.
    let candidates = json!({
        "kind": "players",
        "where": {"kind": "isOpponentOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
        "memberRestriction": {"comparedWithController": {
            "operator": ">=",
            "value": {"kind": "lifeTotal", "player": {"kind": "quantifiedPlayer"}},
            "margin": 2,
        }},
    });
    assert!(player_candidate_restriction_supported(&candidates));
    e.state.players[1].life = 21;
    assert_eq!(e.target_candidates("p0", &candidates), Some(vec![]));
    e.state.players[1].life = 22;
    assert_eq!(
        e.target_candidates("p0", &candidates),
        Some(vec![TargetRef::Player {
            player_id: "p1".into()
        }])
    );
    // A restriction naming another player than the member, an unknown field
    // or an empty restriction is never accepted as an unrestricted slot.
    for restriction in [
        json!({"comparedWithController": {"operator": ">", "value": {"kind": "lifeTotal", "player": {"kind": "abilityController"}}}}),
        json!({"superlative": {"extremum": "greatest"}}),
        json!({}),
    ] {
        let mut refused = candidates.clone();
        refused["memberRestriction"] = restriction;
        assert!(!player_candidate_restriction_supported(&refused));
    }
}

#[test]
fn a_counted_population_reads_its_comparison_with_the_controller() {
    let mut e = engine();
    // `the number of opponents who control more lands than you`, counted
    // over controller-relative `filterPlayers`.
    let population = json!({
        "kind": "filterPlayers",
        "players": {"kind": "opponentsOf", "player": {"kind": "controllerOf", "object": {"kind": "self"}}},
        "comparedWithController": {
            "operator": ">",
            "value": {"kind": "lifeTotal", "player": {"kind": "quantifiedPlayer"}},
            "margin": 0,
        },
    });
    assert!(countable_population_supported(&population));
    assert_eq!(e.population_member_count(&population, "p0"), Some(0));
    e.state.players[1].life = 21;
    assert_eq!(e.population_member_count(&population, "p0"), Some(1));
}
