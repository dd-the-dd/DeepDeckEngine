//! Shared helpers of the proofs that PLAY a card: compile it from its real
//! Oracle text, put it where it belongs, take its legal action, pay and
//! resolve the stack.
use super::*;

/// The compiled card, executable as a whole.
pub(super) fn compiled(
    id: &str,
    type_line: &str,
    mana_cost: &str,
    size: Option<(&str, &str)>,
    text: &str,
) -> CardDefinition {
    let input = PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: size.map(|(power, _)| power.to_string()),
        toughness: size.map(|(_, toughness)| toughness.to_string()),
        oracle: OracleCardParseRequest {
            card_name: id.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(text.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    };
    let compiled = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || compile_playable_card(input))
        .expect("compiler thread starts")
        .join()
        .expect("compiler thread completes")
        .expect("the card compiles");
    assert_eq!(compiled.engine_status, "executable", "{id}: {text}");
    compiled.card
}

/// `definition` as a card `player` owns and controls, ready to act.
pub(super) fn card_of(definition: CardDefinition, player: usize) -> CardInstance {
    let id = definition.id.clone();
    let mut card = test_instance(&id, definition, &format!("player-{player}"));
    card.summoning_sick = false;
    card
}

/// Two players with empty hands, the first one in a main phase with
/// priority and `mana` of every color and colorless floating.
pub(super) fn table(mana: usize) -> GameEngine {
    let mut engine = test_engine(2);
    for player in &mut engine.state.players {
        player.hand.clear();
        player.mana_pool = ["W", "U", "B", "R", "G", "C"]
            .iter()
            .flat_map(|symbol| {
                (0..mana).map(|_| FloatingMana {
                    symbol: (*symbol).to_string(),
                    spend_restriction: None,
                })
            })
            .collect();
    }
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine
}

pub(super) fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

/// The legal actions of `player` with the card `id`.
pub(super) fn offers(engine: &GameEngine, player: usize, id: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(player)
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some(id))
        .collect()
}

/// Takes the first legal action with `id` that `wanted` accepts.
pub(super) fn act(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    wanted: impl Fn(&LegalAction) -> bool,
    provider: &mut dyn DecisionProvider,
) {
    admit(engine);
    engine.state.priority_player = Some(player);
    let offered = offers(engine, player, id);
    let action = offered
        .iter()
        .find(|action| wanted(action))
        .unwrap_or_else(|| panic!("no wanted action of {id} in {offered:#?}"))
        .clone();
    engine
        .apply_priority_action(&action, provider)
        .expect("the action is taken");
}

/// Resolves every object of the stack.
pub(super) fn settle(engine: &mut GameEngine, provider: &mut dyn DecisionProvider) {
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(provider)
            .expect("the stack object resolves");
    }
}

/// `act`, then `settle`, with the first option of every choice.
pub(super) fn play(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    wanted: impl Fn(&LegalAction) -> bool,
) {
    act(engine, player, id, wanted, &mut EmeritusDecisionProvider);
    settle(engine, &mut EmeritusDecisionProvider);
}

pub(super) fn is_cast(action: &LegalAction) -> bool {
    action.kind == ActionKind::CastSpell
}

/// The activation of an ability that is no mana ability.
pub(super) fn is_activation(action: &LegalAction) -> bool {
    action.kind == ActionKind::ActivateAbility && !action_selection_frame::is_mana_ability(action)
}

/// The instance ids of `cards`, sorted.
pub(super) fn ids(cards: &[CardInstance]) -> Vec<&str> {
    let mut ids = cards
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

/// Puts `count` cards of `type_line` named `prefix-N` into a zone.
pub(super) fn vanilla(
    prefix: &str,
    type_line: &str,
    player: usize,
    count: usize,
) -> Vec<CardInstance> {
    (0..count)
        .map(|index| {
            card_of(
                test_definition(&format!("{prefix}-{index}"), type_line),
                player,
            )
        })
        .collect()
}

/// Accepts or declines every offer (`you may ...`), an offered cast
/// included; every other choice takes its first option.
pub(super) struct Offers {
    pub(super) accept: bool,
}

impl DecisionProvider for Offers {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let declines = |action: &LegalAction| {
            action.label.contains("Decline")
                || action
                    .decisions
                    .values()
                    .any(|value| value == &json!(["Decline"]))
        };
        let casts = request.options.iter().any(is_cast);
        let wanted = |action: &LegalAction| {
            if casts {
                is_cast(action) == self.accept
            } else {
                declines(action) != self.accept
            }
        };
        if casts || request.options.iter().any(declines) {
            return Ok(request.options.iter().position(wanted).unwrap_or(0));
        }
        if request.kind == DecisionKind::ResolutionChoice {
            return Ok(0);
        }
        EmeritusDecisionProvider.choose(state, request)
    }
}
