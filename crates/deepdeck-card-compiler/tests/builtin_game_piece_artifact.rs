use deepdeck_card_compiler::game_piece_artifact::generate_artifact;
use deepdeck_engine_state::game_piece_artifact::embedded_artifact;

#[test]
fn generated_builtin_game_piece_runtime_artifact_is_current() {
    let embedded = embedded_artifact().expect("embedded artifact");
    let generated = generate_artifact().expect("regenerated artifact");
    assert_eq!(
        embedded, generated,
        "generated/builtin-game-pieces-runtime.json is stale; regenerate it with the card compiler example"
    );
}
