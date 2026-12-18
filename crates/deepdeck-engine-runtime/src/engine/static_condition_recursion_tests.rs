use super::*;

/// An Aura whose static grants a keyword to the enchanted permanent while
/// that permanent is a creature: the condition reads an effective card
/// type, which reads the static modifiers whose collection evaluates it.
fn conditional_aura() -> Value {
    json!({"kind":"staticAbility","source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "condition":{"kind":"objectMatchesFilter",
            "object":{"kind":"attachedPermanent","attachment":{"kind":"self"}},
            "where":{"kind":"cardTypeContains","value":"Creature"}},
        "modifiers":[{"kind":"grantKeyword","keyword":"deathtouch",
            "objects":{"kind":"attachedPermanent","attachment":{"kind":"self"}}}]})
}

fn board(holder_type: &str) -> GameEngine {
    let filler: CardDefinition = serde_json::from_value(
        json!({"id":"filler","name":"Filler","typeLine":"Artifact","rules":[]}),
    )
    .unwrap();
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 8],
                })
                .collect(),
        },
        8101,
    )
    .unwrap();
    let holder: CardDefinition = serde_json::from_value(json!({"id":"holder","name":"Holder",
        "typeLine":holder_type,"manaCost":"{2}","power":"2","toughness":"2","rules":[]}))
    .unwrap();
    let aura: CardDefinition = serde_json::from_value(json!({"id":"aura","name":"Aura",
        "typeLine":"Enchantment — Aura","manaCost":"{1}",
        "rules":[{"kind":"keywordAbility","source":{"kind":"self"},"ability":{"kind":"enchant","where":null}},
            conditional_aura()]}))
    .unwrap();
    let holder = card_instance("p0", &holder, 71);
    let mut aura = card_instance("p0", &aura, 72);
    aura.attached_to = Some(holder.instance_id.clone());
    engine.state.players[0].battlefield = vec![holder, aura];
    engine
}

fn on_small_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .expect("reading the conditional static does not overflow the stack")
}

#[test]
fn a_static_condition_over_an_effective_type_reads_without_recursing() {
    for (holder_type, granted) in [("Creature — Golem", true), ("Artifact — Equipment", false)]
    {
        let has = on_small_stack(move || {
            let engine = board(holder_type);
            let holder = engine.state.players[0].battlefield[0].clone();
            engine.permanent_has_keyword(&holder, "deathtouch")
        });
        assert_eq!(has, granted, "{holder_type}");
    }
}
