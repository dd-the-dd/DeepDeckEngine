//! The embedded runtime artifact of the built-in named game pieces (tokens
//! such as Treasure or Clue), compiled ahead of time so the parser-free
//! engine can create them. `deepdeck-card-compiler` regenerates it.

use crate::CardDefinition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: &str = "deepdeck-game-piece-runtime/v1";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePieceRuntimeArtifact {
    pub schema_version: String,
    pub compiler: String,
    pub definitions: BTreeMap<String, CardDefinition>,
}

pub fn embedded_artifact() -> Result<GamePieceRuntimeArtifact, String> {
    let artifact: GamePieceRuntimeArtifact = serde_json::from_str(include_str!(
        "../generated/builtin-game-pieces-runtime.json"
    ))
    .map_err(|error| format!("invalid generated game-piece runtime artifact: {error}"))?;
    if artifact.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "unsupported game-piece runtime artifact {}; expected {SCHEMA_VERSION}",
            artifact.schema_version
        ));
    }
    if artifact.compiler != "named-token-native/v1" {
        return Err(format!(
            "unsupported game-piece compiler provenance {}; expected named-token-native/v1",
            artifact.compiler
        ));
    }
    Ok(artifact)
}
