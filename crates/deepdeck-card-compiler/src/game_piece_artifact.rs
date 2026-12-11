//! Regeneration of the embedded built-in game-piece artifact
//! (`deepdeck-engine-state/generated/builtin-game-pieces-runtime.json`).

use deepdeck_card_catalog::{builtin_named_token_names, builtin_named_token_printing};
use deepdeck_engine_runtime::engine::rule_is_executable;
use deepdeck_engine_state::CardDefinition;
use deepdeck_engine_state::game_piece_artifact::{GamePieceRuntimeArtifact, SCHEMA_VERSION};
use deepdeck_oracle::oracle::compile_named_token_catalog_rules;
use std::collections::BTreeMap;

pub fn generate_artifact() -> Result<GamePieceRuntimeArtifact, String> {
    let mut definitions = BTreeMap::new();
    for name in builtin_named_token_names() {
        let printing = builtin_named_token_printing(name)
            .ok_or_else(|| format!("missing built-in named token {name}"))?;
        let oracle = printing
            .oracle_text
            .as_deref()
            .ok_or_else(|| format!("built-in named token {name} has no Oracle text"))?;
        let type_line = printing
            .type_line
            .clone()
            .unwrap_or_else(|| format!("Token - {name}"));
        let mut rules =
            compile_named_token_catalog_rules(name, &type_line, oracle).ok_or_else(|| {
                format!("built-in named token {name} is not covered by the token grammar")
            })?;
        rules.extend(printing.color_indicator_rule());
        for rule in &rules {
            if !rule_is_executable(rule) {
                return Err(format!(
                    "compiled rule for built-in named token {name} is not executable"
                ));
            }
        }
        let definition = CardDefinition {
            id: format!("token:{name}"),
            name: name.to_string(),
            type_line: printing
                .type_line
                .clone()
                .unwrap_or_else(|| format!("Token - {name}")),
            is_commander: false,
            is_token: true,
            is_game_piece: true,
            is_sideboard: false,
            mana_cost: printing.mana_cost.clone().unwrap_or_default(),
            power: printing.power.clone(),
            toughness: printing.toughness.clone(),
            rules,
        };
        definitions.insert(name.to_string(), definition);
    }
    Ok(GamePieceRuntimeArtifact {
        schema_version: SCHEMA_VERSION.to_string(),
        compiler: "named-token-native/v1".to_string(),
        definitions,
    })
}
