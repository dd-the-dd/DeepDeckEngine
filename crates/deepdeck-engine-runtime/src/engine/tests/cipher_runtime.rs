//! Cipher (CR 702.99): the resolving card encoded on a creature, and the
//! copies that creature's combat damage lets its controller cast.
use super::*;

const REMINDER: &str = "Cipher (Then you may exile this spell card encoded on a creature you control. Whenever that creature deals combat damage to a player, its controller may cast a copy of the encoded card without paying its mana cost.)";

/// Printed cards with cipher: name, mana cost and the text before the keyword.
const PRINTED: &[(&str, &str, &str)] = &[
    (
        "Paranoid Delusions",
        "{U}{B}",
        "Target player mills three cards.",
    ),
    (
        "Stolen Identity",
        "{4}{U}{U}",
        "Create a token that's a copy of target artifact or creature.",
    ),
    (
        "Writ of Return",
        "{3}{B}{B}",
        "Return target creature card from your graveyard to the battlefield tapped.",
    ),
    ("Last Thoughts", "{3}{U}", "Draw a card."),
    (
        "Voidwalk",
        "{3}{U}",
        "Exile target creature. Return it to the battlefield under its owner's control at the beginning of the next end step.",
    ),
    (
        "Midnight Recovery",
        "{3}{B}",
        "Return target creature card from your graveyard to your hand.",
    ),
    (
        "Whispering Madness",
        "{2}{U}{B}",
        "Each player discards their hand, then draws cards equal to the greatest number of cards a player discarded this way.",
    ),
    (
        "Arcane Heist",
        "{2}{U}{U}",
        "You may cast target instant or sorcery card from an opponent's graveyard without paying its mana cost. If that spell would be put into their graveyard, exile it instead.",
    ),
    (
        "Call of the Nightwing",
        "{2}{U}{B}",
        "Create a 1/1 blue and black Horror creature token with flying.",
    ),
    (
        "Hands of Binding",
        "{1}{U}",
        "Tap target creature an opponent controls. That creature doesn't untap during its controller's next untap step.",
    ),
    (
        "Undercity Plague",
        "{4}{B}{B}",
        "Target player loses 1 life, discards a card, then sacrifices a permanent of their choice.",
    ),
    ("Mental Vapors", "{3}{B}", "Target player discards a card."),
    ("Shadow Slice", "{4}{B}", "Target opponent loses 3 life."),
];

fn parsed_sorcery(name: &str, mana: &str, body: &str) -> OracleCardParseRequest {
    OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some(mana.to_string()),
        oracle_text: Some(format!("{body}\n{REMINDER}")),
        layout: None,
        faces: Vec::new(),
    }
}

#[test]
fn printed_cards_with_cipher_are_executable() {
    let mut refused = Vec::new();
    for (name, mana, body) in PRINTED {
        let parsed = parse_oracle_card(parsed_sorcery(name, mana, body));
        let executable = parsed
            .abilities
            .iter()
            .filter_map(|ability| ability.rule.as_ref())
            .all(rule_is_executable);
        if parsed.status != "canonical" || !executable {
            refused.push((name, parsed.diagnostics, executable));
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

/// Encodes when asked to, attacks with the bear, casts every offered copy.
struct Encoder {
    encode: bool,
    asked: usize,
    attacked: bool,
}

impl Encoder {
    fn new(encode: bool) -> Self {
        Self {
            encode,
            asked: 0,
            attacked: false,
        }
    }
}

impl DecisionProvider for Encoder {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let options = &request.options;
        let kind = |kind: ActionKind| options.iter().position(|option| option.kind == kind);
        if request.id.contains("cipher:") {
            self.asked += 1;
            return Ok(if self.encode { options.len() - 1 } else { 0 });
        }
        Ok(match request.kind {
            DecisionKind::Attackers if self.attacked => kind(ActionKind::FinishAttackers),
            DecisionKind::Attackers => {
                self.attacked = true;
                kind(ActionKind::DeclareAttacker)
            }
            DecisionKind::Blockers => kind(ActionKind::FinishBlockers),
            DecisionKind::Priority => kind(ActionKind::PassPriority),
            _ => kind(ActionKind::CastSpell),
        }
        .unwrap_or(0))
    }
}

/// Player 0 controls a 2/2 and resolves a life sorcery with cipher.
fn resolve_life_spell(script: &mut Encoder) -> GameEngine {
    let parsed = parse_oracle_card(parsed_sorcery("Lesson", "{0}", "You gain 3 life."));
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.diagnostics);
    let mut spell = test_definition("lesson", "Sorcery");
    spell.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect();
    let mut bear = test_definition("bear", "Creature - Bear");
    bear.power = Some("2".to_string());
    bear.toughness = Some("2".to_string());
    let mut bear = test_instance("bear", bear, "player-0");
    bear.summoning_sick = false;

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![bear];
    engine.state.players[0].hand = vec![test_instance("lesson", spell, "player-0")];
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.kind == ActionKind::CastSpell)
        .expect("the spell can be cast");
    engine
        .apply_priority_action(&cast, script)
        .expect("the spell is cast");
    engine
        .resolve_top_stack(script)
        .expect("the spell resolves");
    assert_eq!(engine.state.players[0].life, 23);
    engine
}

fn ids(cards: &[CardInstance]) -> Vec<&str> {
    cards.iter().map(|card| card.instance_id.as_str()).collect()
}

#[test]
fn an_encoded_card_is_copied_when_its_creature_damages_a_player() {
    let mut script = Encoder::new(true);
    let mut engine = resolve_life_spell(&mut script);
    assert_eq!(ids(&engine.state.players[0].exile), ["lesson"]);
    assert!(engine.state.players[0].graveyard.is_empty());

    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 26, "the copy was cast");
    assert_eq!(
        ids(&engine.state.players[0].exile),
        ["lesson"],
        "the card stays encoded and the copy ceased to exist"
    );
    assert!(engine.state.players[0].graveyard.is_empty());
    assert_eq!(script.asked, 1, "a copy is no card to encode");
}

/// CR 702.99c: the ability stays with the creature when its controller
/// changes, and that controller casts the copy (CR 702.99a).
#[test]
fn the_new_controller_of_the_creature_casts_the_copy() {
    let mut script = Encoder::new(true);
    let mut engine = resolve_life_spell(&mut script);
    let mut bear = engine.state.players[0].battlefield.remove(0);
    bear.controller = "player-1".to_string();
    engine.state.players[1].battlefield.push(bear);
    engine.state.active_player = 1;

    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(engine.state.players[0].life, 21);
    assert_eq!(engine.state.players[1].life, 23);
    assert_eq!(ids(&engine.state.players[0].exile), ["lesson"]);
}

#[test]
fn a_card_that_left_exile_is_no_longer_encoded() {
    let mut script = Encoder::new(true);
    let mut engine = resolve_life_spell(&mut script);
    let card = engine.state.players[0].exile.remove(0);
    engine.state.players[0].hand.push(card);

    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 23, "nothing is copied");
}

#[test]
fn a_player_may_decline_to_encode() {
    let mut script = Encoder::new(false);
    let mut engine = resolve_life_spell(&mut script);
    assert_eq!(script.asked, 1);
    assert_eq!(ids(&engine.state.players[0].graveyard), ["lesson"]);

    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(engine.state.players[0].life, 23, "nothing is encoded");
}
