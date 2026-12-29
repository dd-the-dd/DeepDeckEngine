//! Assist (CR 702.132): another player may pay generic mana of a spell.
use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};

/// Printed cards with assist: name, type line, mana cost and Oracle text.
const PRINTED: &[(&str, &str, &str, &str)] = &[
    (
        "Game Plan",
        "Sorcery",
        "{5}{U}",
        "Assist (Another player can pay up to {5} of this spell's cost.)\nEach player shuffles their hand and graveyard into their library, then draws seven cards. Exile Game Plan.",
    ),
    (
        "Bring Down",
        "Sorcery",
        "{3}{W}",
        "Assist (Another player can pay up to {3} of this spell's cost.)\nDestroy target creature with power 4 or greater.",
    ),
    (
        "Charging Binox",
        "Creature — Beast",
        "{7}{G}",
        "Assist (Another player can pay up to {7} of this spell's cost.)\nTrample",
    ),
    (
        "Spellweaver Duo",
        "Creature — Human Wizard",
        "{6}{U}",
        "Assist (Another player can pay up to {6} of this spell's cost.)\nWhen this creature enters, you may return target tapped creature to its owner's hand.",
    ),
    (
        "The Crowd Goes Wild",
        "Sorcery",
        "{X}{G}",
        "Assist (Another player can pay up to {X} of this spell's cost. You choose the value of X.)\nSupport X. (Put a +1/+1 counter on each of up to X target creatures.)\nEach creature with a +1/+1 counter on it gains trample until end of turn.",
    ),
    (
        "Play of the Game",
        "Sorcery",
        "{6}{W}{W}",
        "Assist (Another player can pay up to {6} of this spell's cost.)\nExile all nonland permanents.",
    ),
    (
        "Bloodborn Scoundrels",
        "Creature — Vampire Rogue",
        "{5}{B}",
        "Assist (Another player can pay up to {5} of this spell's cost.)\nWhen this creature enters, target opponent loses 2 life and you gain 2 life.",
    ),
    (
        "Out of Bounds",
        "Instant",
        "{3}{U}",
        "Assist (Another player can pay up to {3} of this spell's cost.)\nCounter target spell.",
    ),
    (
        "Huddle Up",
        "Sorcery",
        "{2}{U}",
        "Assist (Another player can pay up to {2} of this spell's cost.)\nTwo target players each draw a card.",
    ),
    (
        "Magma Hellion",
        "Creature — Hellion",
        "{6}{R}",
        "Assist (Another player can pay up to {6} of this spell's cost.)\nTrample, haste",
    ),
    (
        "Vampire Charmseeker",
        "Creature — Vampire Wizard",
        "{6}{U}{B}",
        "Assist (Another player can pay up to {6} of this spell's cost.)\nFlying\nWhen this creature enters, return target instant, sorcery, or creature card from a graveyard to its owner's hand.",
    ),
    (
        "Fan Favorite",
        "Creature — Human Rogue",
        "{3}{B}",
        "Assist (Another player can pay up to {3} of this spell's cost.)\n{2}: This creature gets +1/+1 until end of turn. Any player may activate this ability.",
    ),
    (
        "Skystreamer",
        "Creature — Griffin",
        "{4}{W}",
        "Assist (Another player can pay up to {4} of this spell's cost.)\nFlying\nWhen this creature enters, target player gains 4 life.",
    ),
    (
        "Dwarven Lightsmith",
        "Creature — Dwarf Cleric",
        "{5}{W}",
        "Assist (Another player can pay up to {5} of this spell's cost.)\nWhen this creature enters, creatures your team controls get +1/+1 until end of turn.",
    ),
    (
        "Gang Up",
        "Instant",
        "{X}{B}",
        "Assist (Another player can pay up to {X} of this spell's cost. You choose the value of X.)\nDestroy target creature with power X or less.",
    ),
    (
        "Lava-Field Overlord",
        "Creature — Dragon",
        "{7}{R}{R}",
        "Assist (Another player can pay up to {7} of this spell's cost.)\nFlying\nWhen this creature enters, it deals 4 damage to target creature an opponent controls.",
    ),
];

fn request(name: &str, type_line: &str, mana: &str, text: &str) -> OracleCardParseRequest {
    OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: (!mana.is_empty()).then(|| mana.to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    }
}

#[test]
fn printed_cards_with_assist_are_executable() {
    let mut refused = Vec::new();
    for (name, type_line, mana, text) in PRINTED {
        let parsed = parse_oracle_card(request(name, type_line, mana, text));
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

fn compiled(name: &str) -> CardDefinition {
    let (type_line, mana, text) = PRINTED
        .iter()
        .find(|card| card.0 == name)
        .map(|card| (card.1, card.2, card.3))
        .unwrap_or(("Basic Land — Forest", "", "({T}: Add {G}.)"));
    let size = type_line.contains("Creature").then(|| "2".to_string());
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: size.clone(),
        toughness: size,
        oracle: request(name, type_line, mana, text),
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

/// Player 0 holds `spell`; each player controls that many Forests.
fn board(spell: &str, forests: [usize; 2]) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].hand = vec![test_instance("spell", compiled(spell), "player-0")];
    for (player, count) in forests.into_iter().enumerate() {
        let owner = format!("player-{player}");
        engine.state.players[player].battlefield = (0..count)
            .map(|land| {
                test_instance(
                    &format!("forest-{player}-{land}"),
                    compiled("Forest"),
                    &owner,
                )
            })
            .collect();
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Player 0 casts its spell once with help; player 1 pays `help`.
struct Assisted {
    help: i32,
    offers: Vec<Vec<String>>,
    asked: Vec<(String, Vec<i64>)>,
}

impl Assisted {
    fn paying(help: i32) -> Self {
        Self {
            help,
            offers: Vec::new(),
            asked: Vec::new(),
        }
    }
}

impl DecisionProvider for Assisted {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let options = &request.options;
        if request.kind == DecisionKind::Priority {
            let casts = |option: &&LegalAction| option.kind == ActionKind::CastSpell;
            if request.player_id == "player-0" {
                self.offers.push(
                    options
                        .iter()
                        .filter(casts)
                        .map(|option| option.label.clone())
                        .collect(),
                );
            }
            return Ok(options
                .iter()
                .rposition(|option| option.id.contains(":assist:"))
                .or_else(|| {
                    options
                        .iter()
                        .position(|option| option.kind == ActionKind::PassPriority)
                })
                .expect("passing is offered"));
        }
        let amounts = options
            .iter()
            .filter_map(|option| option.decisions.get("assistAmount"))
            .filter_map(Value::as_i64)
            .collect::<Vec<_>>();
        if amounts.is_empty() {
            return Ok(0);
        }
        let chosen = amounts
            .iter()
            .position(|amount| *amount == i64::from(self.help))
            .expect("the amount is offered");
        self.asked.push((request.player_id.clone(), amounts));
        Ok(chosen)
    }
}

fn untapped(engine: &GameEngine, player: usize) -> usize {
    engine.state.players[player]
        .battlefield
        .iter()
        .filter(|card| card.definition.name == "Forest" && !card.tapped)
        .count()
}

fn resolved(engine: &GameEngine, name: &str) -> bool {
    engine.state.players[0]
        .battlefield
        .iter()
        .any(|card| card.definition.name == name)
}

/// `{7}{G}`: the other player pays what they choose, the caster the rest.
#[test]
fn another_player_pays_part_of_the_generic_mana() {
    let mut engine = board("Charging Binox", [3, 6]);
    let mut provider = Assisted::paying(5);
    engine
        .run_priority_window(&mut provider)
        .expect("the window ends");
    // The caster alone cannot pay eight mana.
    assert_eq!(provider.offers[0].len(), 1, "{:?}", provider.offers);
    assert_eq!(
        provider.asked,
        vec![("player-1".to_string(), (0..=6).collect::<Vec<_>>())]
    );
    assert!(resolved(&engine, "Charging Binox"));
    assert_eq!((untapped(&engine, 0), untapped(&engine, 1)), (0, 1));
}

/// Colored mana is the caster's own: eight Forests across the table cast
/// nothing for a player without one.
#[test]
fn assist_never_pays_colored_mana() {
    let mut engine = board("Charging Binox", [0, 8]);
    let mut provider = Assisted::paying(0);
    engine
        .run_priority_window(&mut provider)
        .expect("the window ends");
    // A player who can only pass is not asked.
    assert!(
        provider.offers.iter().all(Vec::is_empty),
        "{:?}",
        provider.offers
    );
}

/// A player who does not help leaves the cast unpaid: it is reversed.
#[test]
fn a_cast_the_caster_cannot_finish_paying_is_reversed() {
    let mut engine = board("Charging Binox", [3, 6]);
    let mut provider = Assisted::paying(4);
    engine
        .run_priority_window(&mut provider)
        .expect("the window ends");
    assert_eq!(provider.asked.len(), 1);
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert_eq!((untapped(&engine, 0), untapped(&engine, 1)), (3, 6));
    assert!(
        provider.offers.iter().skip(1).all(Vec::is_empty),
        "the refused cast is not offered again: {:?}",
        provider.offers
    );
}

/// The caster chooses X, counting on the mana of the other player.
#[test]
fn x_counts_the_mana_of_the_other_player() {
    let engine = board("The Crowd Goes Wild", [1, 4]);
    let actions = engine
        .try_legal_priority_actions(0)
        .expect("legal actions are read");
    let greatest = actions
        .iter()
        .filter(|action| action.decisions.contains_key("assistPlayerId"))
        .filter_map(|action| action.decisions["xValue"].as_i64())
        .max();
    assert_eq!(greatest, Some(4));
}
