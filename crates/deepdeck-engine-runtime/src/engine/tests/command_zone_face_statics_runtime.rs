//! Runtime proof that the static abilities of command-zone faces, compiled
//! from Oracle text by the production compiler, function from the command
//! zone (CR 113.6): a face-up plane's static applies under the planar
//! controller only while the plane is face up (CR 311.4, 311.5), and a
//! vanguard's static applies under its owner (CR 902.6), which keeps the
//! vanguard out of the library (CR 902.3).
use super::*;

fn compile(name: &str, type_line: &str, layout: &str, oracle_text: &str) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: Some(layout.to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .collect::<Vec<_>>();
    for rule in &rules {
        assert!(rule_is_executable(rule), "{rule:#}");
        assert_eq!(rule["activeWhile"]["zone"]["kind"], "command", "{rule:#}");
    }
    definition(name, type_line, None, rules)
}

fn definition(
    name: &str,
    type_line: &str,
    power: Option<&str>,
    rules: Vec<Value>,
) -> CardDefinition {
    CardDefinition {
        id: name.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{1}".to_string(),
        power: power.map(ToOwned::to_owned),
        toughness: power.map(ToOwned::to_owned),
        rules,
    }
}

fn engine_with(command_cards: Vec<CardDefinition>) -> GameEngine {
    let filler = definition("filler", "Instant", None, Vec::new());
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: std::iter::repeat_n(filler.clone(), 12)
                        .chain(if index == 0 {
                            command_cards.clone()
                        } else {
                            Vec::new()
                        })
                        .collect(),
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7,
    )
    .unwrap()
}

/// Puts a vanilla 2/2 onto `player_index`'s battlefield and returns it.
fn put_bear(engine: &mut GameEngine, player_index: usize, index: usize) -> CardInstance {
    let bear = definition(
        "Probe Bear",
        "Creature \u{2014} Bear",
        Some("2"),
        Vec::new(),
    );
    let player_id = engine.state.players[player_index].id.clone();
    let bear = card_instance(&player_id, &bear, index);
    engine.state.players[player_index]
        .battlefield
        .push(bear.clone());
    bear
}

#[test]
fn a_face_up_plane_static_applies_only_while_the_plane_is_face_up() {
    let plane = compile(
        "Krosa",
        "Plane \u{2014} Dominaria",
        "planar",
        "All creatures get +2/+2.",
    );
    let mut engine = engine_with(vec![plane]);
    assert_eq!(
        engine
            .state
            .command_zone_variants
            .face_up_planar_cards
            .len(),
        1
    );
    let bear = put_bear(&mut engine, 1, 200);
    assert_eq!(engine.current_power(&bear), 4);
    // Planeswalked away: the plane is no longer face up in the command zone.
    engine
        .state
        .command_zone_variants
        .face_up_planar_cards
        .clear();
    assert_eq!(engine.current_power(&bear), 2);
}

#[test]
fn a_vanguard_static_applies_to_its_owner_only() {
    let vanguard = compile(
        "Probe Avatar",
        "Vanguard",
        "vanguard",
        "Creatures you control get +1/+0.",
    );
    let mut engine = engine_with(vec![vanguard]);
    // CR 902.3, 902.5: no deck card; face up in its owner's command zone.
    assert_eq!(engine.state.players[0].library.len(), 12);
    assert_eq!(
        engine.state.command_zone_variants.owned_command_cards.len(),
        1
    );
    let own = put_bear(&mut engine, 0, 200);
    let other = put_bear(&mut engine, 1, 201);
    assert_eq!(engine.current_power(&own), 3);
    assert_eq!(engine.current_power(&other), 2);
}

#[test]
fn a_plane_static_granting_another_quoted_mana_ability_is_an_executable_grant() {
    let plane = compile(
        "Probe Plane",
        "Plane \u{2014} Probe",
        "planar",
        "Lands you control have \"{T}: Add {R}.\"",
    );
    let engine = engine_with(vec![plane]);
    let sites = engine.battlefield_static_modifier_sites();
    assert!(sites.iter().any(|site| {
        value_kind(&site.modifier) == Some("grantActivatedAbility")
            && site.source.definition.name == "Probe Plane"
            && site.source.controller == "player-0"
            && engine.static_modifier_site_is_active(site)
    }));
}
