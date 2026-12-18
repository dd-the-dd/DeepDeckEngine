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
