//! The threshold of `with mana value less than or equal to the number of
//! cards in its controller's graveyard` is read per candidate controller.
use super::super::*;

fn definition(id: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": type_line, "manaCost": mana_cost,
        "power": "2", "toughness": "2", "rules": [],
    }))
    .unwrap()
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Artifact", "");
    GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 4],
                })
                .collect(),
        },
        4417,
    )
    .unwrap()
}

fn creatures_up_to_their_controllers_graveyard() -> Value {
    json!({
        "kind": "permanents",
        "where": { "kind": "and", "operands": [
            { "kind": "cardTypeContains", "value": "Creature" },
            {
                "kind": "compare",
                "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                "operator": "<=",
                "right": { "kind": "countCards", "where": null, "zone": {
                    "kind": "graveyard",
                    "player": { "kind": "controllerOf", "object": { "kind": "candidate" } },
                } },
            },
        ] },
    })
}

fn candidate_ids(engine: &GameEngine, candidates: &Value) -> BTreeSet<String> {
    engine
        .target_candidates("p0", candidates)
        .expect("a supported candidate domain")
        .into_iter()
        .filter_map(|target| match target {
            TargetRef::Permanent { instance_id } => Some(instance_id),
            _ => None,
        })
        .collect()
}

#[test]
fn each_candidate_compares_with_its_own_controllers_graveyard() {
    let mut engine = engine();
    let bear = definition("bear", "Creature — Bear", "{1}{G}");
    let mine = card_instance("p0", &bear, 1);
    let theirs = card_instance("p1", &bear, 2);
    let (mine_id, theirs_id) = (mine.instance_id.clone(), theirs.instance_id.clone());
    engine.state.players[0].battlefield.push(mine);
    engine.state.players[1].battlefield.push(theirs);
    let candidates = creatures_up_to_their_controllers_graveyard();
    assert!(target_candidates_supported(&candidates));
    assert!(candidate_ids(&engine, &candidates).is_empty());

    // Two cards in the enumerating player's graveyard never help against
    // the opponent's creature.
    let card = definition("card", "Instant", "{U}");
    for index in 0..2 {
        engine.state.players[0]
            .graveyard
            .push(card_instance("p0", &card, 10 + index));
    }
    assert_eq!(
        candidate_ids(&engine, &candidates),
        BTreeSet::from([mine_id.clone()])
    );
    for index in 0..2 {
        engine.state.players[1]
            .graveyard
            .push(card_instance("p1", &card, 20 + index));
    }
    assert_eq!(
        candidate_ids(&engine, &candidates),
        BTreeSet::from([mine_id, theirs_id.clone()])
    );

    // A controller restriction still applies.
    let mut opponents = candidates.clone();
    opponents["controller"] = json!({
        "kind": "opponentsOf",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    assert_eq!(
        candidate_ids(&engine, &opponents),
        BTreeSet::from([theirs_id])
    );
}

/// The owner of the candidate, or a zone the reading player cannot count,
/// has no reading here and is refused by the support check.
#[test]
fn another_relation_of_the_candidate_is_unsupported() {
    let mut candidates = creatures_up_to_their_controllers_graveyard();
    candidates["where"]["operands"][1]["right"]["zone"]["player"]["kind"] = json!("ownerOf");
    assert!(!target_candidates_supported(&candidates));
}
