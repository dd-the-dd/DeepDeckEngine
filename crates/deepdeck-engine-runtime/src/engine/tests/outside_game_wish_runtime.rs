use super::*;

const BURNING_WISH: &str = "You may reveal a sorcery card you own from outside the game and put it into your hand. Exile Burning Wish.";

#[derive(Default)]
struct AcceptingRecorder {
    requests: Vec<(String, String, usize)>,
}

impl DecisionProvider for AcceptingRecorder {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.requests.push((
            request.player_id.clone(),
            format!("{:?}", request.kind),
            request.options.len(),
        ));
        // Accept an optional action; otherwise take the first option.
        Ok(request
            .options
            .iter()
            .position(|option| {
                let label = option.label.to_ascii_lowercase();
                label.starts_with("yes") || label.contains("perform") || label.contains("wished")
            })
            .unwrap_or(0))
    }
}

/// A wish reads its controller's sideboard as the cards they own from
/// outside the game (CR 400.11b): resolving Burning Wish offers the
/// sideboard sorcery, puts it into the hand and exiles the wish.
#[test]
fn a_wish_offers_and_fetches_a_sideboard_card() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Burning Wish".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{1}{R}".to_string()),
        oracle_text: Some(BURNING_WISH.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");
    let mut wish = test_definition("burning-wish", "Sorcery");
    wish.name = "Burning Wish".to_string();
    wish.mana_cost = "{1}{R}".to_string();
    wish.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("primitive IR"))
        .collect();
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = (0..2)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[0].hand = vec![test_instance("wish", wish, "player-0")];
    let mut wished = test_definition("wished-sorcery", "Sorcery");
    wished.is_sideboard = true;
    let mut other = test_definition("sideboard-creature", "Creature \u{2014} Bear");
    other.is_sideboard = true;
    engine.state.players[0].sideboard = vec![
        test_instance("wished-sorcery", wished, "player-0"),
        test_instance("sideboard-creature", other, "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("wish")
        })
        .expect("the wish can be cast");
    let mut provider = AcceptingRecorder::default();
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("cast the wish");
    engine
        .resolve_top_stack(&mut provider)
        .expect("resolve the wish");
    let player = &engine.state.players[0];
    assert!(
        player
            .hand
            .iter()
            .any(|card| card.instance_id == "wished-sorcery"),
        "the sideboard sorcery reaches the hand; decisions: {:?}; sideboard: {:?}",
        provider.requests,
        player
            .sideboard
            .iter()
            .map(|card| &card.instance_id)
            .collect::<Vec<_>>()
    );
    assert!(player.exile.iter().any(|card| card.instance_id == "wish"));
}

const WISH: &str = "You may play a card you own from outside the game this turn.";

fn parsed_definition(id: &str, type_line: &str, mana_cost: &str, text: &str) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{id}: {:?}", parsed.diagnostics);
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    definition.rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("primitive IR"))
        .collect();
    definition
}

/// Wish in hand with blue mana to cast it; a sorcery and a land in the
/// sideboard, and a land in hand. Wish is cast and resolved.
fn engine_after_wish_resolves(provider: &mut AcceptingRecorder) -> GameEngine {
    let wish = parsed_definition("Wish", "Sorcery", "{2}{R}", WISH);
    let mut sorcery = parsed_definition("sideboard-sorcery", "Sorcery", "{0}", "You gain 3 life.");
    sorcery.is_sideboard = true;
    let mut land = test_definition("sideboard-land", "Basic Land \u{2014} Mountain");
    land.is_sideboard = true;
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].mana_pool = (0..3)
        .map(|_| FloatingMana {
            symbol: "R".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[0].hand = vec![
        test_instance("wish", wish, "player-0"),
        test_instance(
            "hand-land",
            test_definition("hand-land", "Basic Land \u{2014} Mountain"),
            "player-0",
        ),
    ];
    engine.state.players[0].sideboard = vec![
        test_instance("sideboard-sorcery", sorcery, "player-0"),
        test_instance("sideboard-land", land, "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert!(
        outside_game_actions(&engine).is_empty(),
        "nothing outside the game is playable before Wish resolves"
    );
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some("wish")
        })
        .expect("Wish can be cast");
    engine
        .apply_priority_action(&cast, provider)
        .expect("cast Wish");
    engine.resolve_top_stack(provider).expect("resolve Wish");
    engine
}

fn outside_game_actions(engine: &GameEngine) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                == Some("outsideGame")
        })
        .collect()
}

fn outside_game_action(engine: &GameEngine, kind: ActionKind, card: &str) -> Option<LegalAction> {
    outside_game_actions(engine)
        .into_iter()
        .find(|action| action.kind == kind && action.card_instance_id.as_deref() == Some(card))
}

/// Wish's permission (CR 400.11a): the card is chosen when it is played,
/// with its usual timing and costs, and the first card played through it
/// uses the permission up.
#[test]
fn a_wish_permission_plays_one_card_from_outside_the_game() {
    let mut provider = AcceptingRecorder::default();
    let mut engine = engine_after_wish_resolves(&mut provider);
    assert!(
        outside_game_action(&engine, ActionKind::PlayLand, "sideboard-land").is_some(),
        "the sideboard land is a legal land play"
    );
    let cast = outside_game_action(&engine, ActionKind::CastSpell, "sideboard-sorcery")
        .expect("the sideboard sorcery can be cast");
    engine
        .apply_priority_action(&cast, &mut provider)
        .expect("cast the sorcery from outside the game");
    assert!(
        engine.state.players[0]
            .sideboard
            .iter()
            .all(|card| card.instance_id != "sideboard-sorcery")
    );
    engine
        .resolve_top_stack(&mut provider)
        .expect("resolve the sorcery");
    assert_eq!(engine.state.players[0].life, 23);
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "sideboard-sorcery")
    );
    assert!(
        outside_game_actions(&engine).is_empty(),
        "the permission is used: no second card from outside the game"
    );
    assert!(
        engine
            .legal_priority_actions(0)
            .iter()
            .any(|action| action.kind == ActionKind::PlayLand
                && action.card_instance_id.as_deref() == Some("hand-land")),
        "the turn's land play is still available from the hand"
    );
}

/// A land played through the permission is the turn's land play and uses
/// the permission; an unused permission ends with the turn.
#[test]
fn a_wish_land_is_the_land_play_and_an_unused_permission_expires() {
    let mut provider = AcceptingRecorder::default();
    let mut engine = engine_after_wish_resolves(&mut provider);
    let play = outside_game_action(&engine, ActionKind::PlayLand, "sideboard-land")
        .expect("the sideboard land is a legal land play");
    engine
        .apply_priority_action(&play, &mut provider)
        .expect("play the land from outside the game");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "sideboard-land")
    );
    assert!(
        outside_game_actions(&engine).is_empty(),
        "the permission is used by the land"
    );
    assert!(
        !engine
            .legal_priority_actions(0)
            .iter()
            .any(|action| action.kind == ActionKind::PlayLand),
        "the land from outside the game was the turn's land play"
    );

    let mut engine = engine_after_wish_resolves(&mut provider);
    engine.cleanup(&mut provider).expect("cleanup");
    engine.state.step = GameStep::PrecombatMain;
    assert!(
        outside_game_actions(&engine).is_empty(),
        "the unused permission ends with the turn"
    );
}
