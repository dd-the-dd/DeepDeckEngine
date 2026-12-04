//! Times seeded random games between two deck snapshots.
//!
//! Each snapshot is a DeepDeck deck JSON (`cards[]` with `name`, `quantity`,
//! `section`, `manaCost`, `typeLine`, `oracleText`). Power and toughness come
//! from the local card catalog (`MTG_CARD_CATALOG_PATH`). The same seed replays
//! the same games while the legal-action set is unchanged, so the wall time
//! and the event counts compare engine revisions.
//!
//! cargo run --release --example legal_priority_bench -- \
//!     --deck-a eldrazi.json --deck-b delver.json --seed 1737717608 --games 4

use mtg_engine::card_catalog::named_card_printing;
use mtg_engine::engine::{
    CardDefinition, GameSetup, PlayerDeck, RandomSimulationRequest, simulate_random_games,
};
use mtg_engine::model::{PlayableCardInput, compile_playable_card};
use mtg_engine::oracle::OracleCardParseRequest;
use serde_json::Value;
use std::fs;
use std::time::Instant;

fn argument(name: &str) -> Option<String> {
    let arguments = std::env::args().collect::<Vec<_>>();
    arguments
        .windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
}

fn load_deck(path: &str) -> Vec<CardDefinition> {
    let snapshot: Value = serde_json::from_slice(
        &fs::read(path).unwrap_or_else(|error| panic!("failed to read {path}: {error}")),
    )
    .unwrap_or_else(|error| panic!("failed to parse {path}: {error}"));
    let mut cards = Vec::new();
    for card in snapshot["cards"].as_array().expect("deck cards") {
        if card["section"].as_str() != Some("main") {
            continue;
        }
        let name = text(card, "name").expect("card name");
        let printing = named_card_printing(&name).ok().flatten();
        let compilation = compile_playable_card(PlayableCardInput {
            id: text(card, "oracleId").unwrap_or_else(|| name.clone()),
            face_id: None,
            is_token: false,
            is_game_piece: false,
            is_sideboard: false,
            power: printing.and_then(|printing| printing.power.clone()),
            toughness: printing.and_then(|printing| printing.toughness.clone()),
            oracle: OracleCardParseRequest {
                card_name: name.clone(),
                faces: Vec::new(),
                layout: None,
                mana_cost: text(card, "manaCost"),
                oracle_text: text(card, "oracleText"),
                type_line: text(card, "typeLine").expect("type line"),
            },
        })
        .unwrap_or_else(|error| panic!("{name} compilation failed: {error}"));
        let quantity = card["quantity"].as_u64().unwrap_or(1) as usize;
        cards.extend(std::iter::repeat_n(compilation.card, quantity));
    }
    cards
}

fn main() {
    mtg_engine::install_card_compiler();
    let deck_a = load_deck(&argument("--deck-a").expect("--deck-a"));
    let deck_b = load_deck(&argument("--deck-b").expect("--deck-b"));
    let seed = argument("--seed")
        .and_then(|value| value.parse().ok())
        .unwrap_or(1_737_717_608u64);
    let games = argument("--games")
        .and_then(|value| value.parse().ok())
        .unwrap_or(4usize);
    let max_turns = argument("--max-turns")
        .and_then(|value| value.parse().ok())
        .unwrap_or(30u32);
    let setup = GameSetup {
        opening_hand_size: 7,
        players: [deck_a, deck_b]
            .into_iter()
            .enumerate()
            .map(|(index, cards)| PlayerDeck {
                cards,
                id: format!("player-{}", index + 1),
                name: format!("Random client {}", index + 1),
                starting_life: 20,
            })
            .collect(),
        starting_player: 0,
    };
    for game in 0..games {
        let started = Instant::now();
        let summary = simulate_random_games(RandomSimulationRequest {
            games: 1,
            max_turns,
            seed: seed.wrapping_add(game as u64),
            setup: setup.clone(),
        })
        .expect("random simulation completes");
        let run = &summary.games[0];
        println!(
            "game={game} seed={} elapsedMs={} turns={} events={} status={:?}",
            run.seed,
            started.elapsed().as_millis(),
            run.turns,
            run.event_count,
            run.status,
        );
    }
}
